package gallery.host

import androidx.compose.runtime.Composer
import gallery.Embed
import gallery.wire.Arg
import gallery.wire.Event
import gallery.wire.Value
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method
import java.lang.reflect.Proxy
import kotlin.math.max
import kotlin.metadata.KmFunction
import kotlin.metadata.KmValueParameter
import kotlin.metadata.declaresDefaultValue
import kotlin.metadata.jvm.KotlinClassMetadata
import kotlin.metadata.jvm.signature
import java.lang.reflect.Array as JvmArray

// Parameters to each `$changed` and each `$default`
// integer the Compose compiler adds.
private const val PARAMS_PER_CHANGED = 10
private const val PARAMS_PER_DEFAULT = 31

internal class Embedded(
    val id: String,
    private val method: Method,
    private val params: List<KmValueParameter>,
) {
    private val loader = method.declaringClass.classLoader

    val callbacks: List<String> = params.filter { it.type.isCallback(loader) }.map { it.name }

    init {
        method.isAccessible = true
        val unsupported = params.filterNot {
            it.declaresDefaultValue || it.type.isShared(loader) || it.type.isCallback(loader)
        }
        require(unsupported.isEmpty()) {
            val which = unsupported.joinToString { "`${it.name}: ${it.type.written()}`" }
            "`$id` needs $which, which no scene can give: declare a default for each"
        }
    }

    // An object for each callback, to keep with the stage:
    // to Compose, a new one is a change.
    fun listeners(tell: (Event) -> Unit): Map<String, Any> = params
        .withIndex()
        .filter { (_, param) -> param.name in callbacks }
        .associate { (at, param) ->
            param.name to listener(method.parameterTypes[at], param.name, tell)
        }

    private fun listener(type: Class<*>, name: String, tell: (Event) -> Unit): Any =
        Proxy.newProxyInstance(loader, arrayOf(type)) { self, called, given ->
            when (called.name) {
                "invoke" -> tell(Event(name, given.orEmpty().map(::told)))
                "equals" -> self === given[0]
                "hashCode" -> System.identityHashCode(self)
                else -> name
            }
        }

    // What each parameter is given, by position;
    // a null is one left to its default.
    fun bind(args: List<Arg>, listeners: Map<String, Any>): Array<Any?> {
        val unknown = args.map { it.name } - params.map { it.name }.toSet()
        require(unknown.isEmpty()) {
            "`$id` takes no ${unknown.joinToString { "`$it`" }}; ${signature()}"
        }
        return Array(params.size) { at ->
            val param = params[at]
            val given = args.lastOrNull { it.name == param.name }?.value
            if (given == null || given is Value.Default) {
                val listener = listeners[param.name].takeIf { given == null }
                require(listener != null || param.declaresDefaultValue) {
                    "`$id` needs `${param.name}`; ${signature()}"
                }
                return@Array listener
            }
            requireNotNull(given.passedAs(param.type, method.parameterTypes[at])) {
                val typed = "`${param.name}` of `$id` is of type ${param.type.written()}"
                if (param.type.isShared(loader)) {
                    "$typed, and the scene gave it ${given.shown()}"
                } else {
                    "$typed, which no scene can give: leave it out"
                }
            }
        }
    }

    private fun signature(): String {
        val written = params.map {
            "${it.name}: ${it.type.written()}${if (it.declaresDefaultValue) " = …" else ""}"
        }
        return if (written.isEmpty()) "it takes nothing" else "it takes ${written.joinToString()}"
    }

    // Calls it as compiled code would, with what `bind` made.
    //
    // Not `ComposableMethod.invoke` of the Compose runtime:
    // as of 1.13.0 that passes null for a parameter left
    // to its default, which `Method.invoke` refuses for a primitive.
    fun invoke(composer: Composer, bound: Array<Any?>) {
        val types = method.parameterTypes
        val changed = max(1, (params.size + PARAMS_PER_CHANGED - 1) / PARAMS_PER_CHANGED)
        val firstDefault = params.size + 1 + changed
        val passed =
            Array(types.size) { at ->
                when {
                    at < params.size -> bound[at] ?: zero(types[at])
                    at == params.size -> composer
                    at < firstDefault -> 0
                    else -> defaults(bound, at - firstDefault)
                }
            }
        try {
            method.invoke(null, *passed)
        } catch (thrown: InvocationTargetException) {
            throw thrown.targetException
        }
    }

    // The `nth` integer with a bit set
    // for each parameter left to its default.
    private fun defaults(bound: Array<Any?>, nth: Int): Int {
        val start = nth * PARAMS_PER_DEFAULT
        val covered = start until minOf(start + PARAMS_PER_DEFAULT, params.size)
        return covered
            .filter { bound[it] == null }
            .fold(0) { mask, at -> mask or (1 shl (at - start)) }
    }
}

// What a field of `type` holds before anything is put in it.
private fun zero(type: Class<*>): Any? = JvmArray.get(JvmArray.newInstance(type, 1), 0)

// The composables marked `@Embed`
// in the file compiled to `facade`.
internal fun embedsIn(facade: Class<*>): List<Embedded> {
    val marked =
        facade.declaredMethods.mapNotNull { method ->
            method.getAnnotation(Embed::class.java)?.let { it to method }
        }
    if (marked.isEmpty()) return emptyList()
    val metadata =
        facade.getAnnotation(Metadata::class.java)?.let { KotlinClassMetadata.readStrict(it) }
    val functions = (metadata as? KotlinClassMetadata.FileFacade)?.kmPackage?.functions
    return marked.map { (embed, method) ->
        requireNotNull(functions) {
            "`${embed.id}` is in ${facade.name}: only a function at a file's top level can be `@Embed`"
        }
        embedded(embed.id, method, functions.filter { it.signature?.name == method.name })
    }
}

private fun embedded(id: String, method: Method, named: List<KmFunction>): Embedded {
    require(Composer::class.java in method.parameterTypes) { "`$id` is not `@Composable`" }
    val function =
        requireNotNull(named.singleOrNull()) {
            // Without the hash Kotlin adds for a `Color` or a `Dp`.
            val name = method.name.substringBefore('-')
            "`$id` marks one of ${named.size} functions called `$name`: rename the function"
        }
    require(function.receiverParameterType == null && function.typeParameters.isEmpty()) {
        "`$id` has a receiver or a type parameter, which no scene can give"
    }
    return Embedded(id, method, function.valueParameters)
}
