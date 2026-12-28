package gallery

/**
 * Lets a gallery scene draw this top-level composable,
 * as `ctx.compose_stage(ui, stage, id, args)`.
 *
 * What it may take is in gallery's `docs/kotlin.md`;
 * any other parameter needs a default.
 */
@Target(AnnotationTarget.FUNCTION)
@Retention(AnnotationRetention.RUNTIME)
public annotation class Embed(public val id: String)
