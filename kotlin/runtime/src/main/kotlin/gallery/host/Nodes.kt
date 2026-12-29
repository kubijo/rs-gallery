@file:OptIn(ExperimentalComposeUiApi::class, InternalComposeUiApi::class)

package gallery.host

import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.platform.PlatformContext
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsConfiguration
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsOwner
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.round
import androidx.compose.ui.unit.roundToIntRect
import gallery.wire.Area
import gallery.wire.Node
import gallery.wire.Range
import gallery.wire.Role
import gallery.wire.Toggled
import androidx.compose.ui.semantics.Role as ComposeRole

// What is on a stage, as its semantics tell of it.
internal class Nodes : PlatformContext.SemanticsOwnerListener {
    // The content's, then those of what opened over it.
    private val owners = mutableListOf<SemanticsOwner>()
    private var changed = true
    private var told: List<Node>? = null

    override fun onSemanticsOwnerAppended(semanticsOwner: SemanticsOwner) {
        owners += semanticsOwner
        changed = true
    }

    override fun onSemanticsOwnerRemoved(semanticsOwner: SemanticsOwner) {
        owners -= semanticsOwner
        changed = true
    }

    override fun onSemanticsChange(semanticsOwner: SemanticsOwner) {
        changed = true
    }

    override fun onLayoutChange(semanticsOwner: SemanticsOwner, semanticsNodeId: Int) {
        changed = true
    }

    // All of it, unless that is as it was last told.
    //
    // Compose tells of no move that takes only drawing,
    // as a slide does: `redrawn` is whether there may be one.
    fun news(redrawn: Boolean): List<Node>? {
        if (!changed && !redrawn) return null
        changed = false
        val now = owners.flatMap { it.rootSemanticsNode.described() }
        return now.takeIf { it != told }?.also { told = it }
    }

    // From the top, as what a dialog covers
    // goes on saying it has focus.
    fun focused(): Int? =
        topmost().firstOrNull { it.config.getOrNull(SemanticsProperties.Focused) == true }?.id

    // Whether it took it.
    fun focus(id: Int): Boolean {
        val node = topmost().firstOrNull { it.id == id }
        val request = node?.config?.getOrNull(SemanticsActions.RequestFocus)?.action
        return request?.invoke() == true
    }

    private fun topmost() =
        owners.asReversed().asSequence().flatMap { it.rootSemanticsNode.withAllInIt() }
}

private fun SemanticsNode.withAllInIt(): Sequence<SemanticsNode> = sequence {
    yield(this@withAllInIt)
    for (child in children) yieldAll(child.withAllInIt())
}

// As a node, or as those in it if it says nothing itself.
private fun SemanticsNode.described(link: String? = null): List<Node> {
    val links = ArrayDeque(config.texts().flatMap { it.links() })
    val children =
        children.flatMap { child ->
            val isLink = SemanticsProperties.LinkTestMarker in child.config
            child.described(if (isLink) links.removeFirstOrNull() else null)
        }
    val role = config.role() ?: return children
    val text = config.texts().joined() ?: link
    // Two of one name would leave a play to say which.
    if (role == Role.Label && children.singleOrNull()?.label == text) return children
    val description =
        config.getOrNull(SemanticsProperties.ContentDescription).orEmpty().joined()
    val selected = config.getOrNull(SemanticsProperties.Selected)
    val isRadio = role == Role.RadioButton
    return listOf(
        Node(
            id = id,
            role = role,
            label = text ?: description,
            description = description.takeIf { text != null },
            value =
            config.getOrNull(SemanticsProperties.EditableText)?.text
                ?: config.getOrNull(SemanticsProperties.StateDescription),
            range = config.range(),
            toggled =
            config.getOrNull(SemanticsProperties.ToggleableState)?.toggled()
                ?: selected.takeIf { isRadio }?.let { ToggleableState(it).toggled() },
            selected = selected.takeUnless { isRadio },
            disabled = SemanticsProperties.Disabled in config,
            fixed = config.getOrNull(SemanticsProperties.IsEditable) == false,
            focusable = SemanticsProperties.Focused in config,
            bounds = IntRect(positionInWindow.round(), size).area(),
            shown = boundsInWindow.roundToIntRect().area(),
            children = children,
        ),
    )
}

private fun SemanticsConfiguration.texts() = getOrNull(SemanticsProperties.Text).orEmpty()

private fun List<CharSequence>.joined() = joinToString(" ").takeIf { it.isNotBlank() }

// What each of its links reads, which their own nodes,
// one for each in this order, leave out.
private fun AnnotatedString.links(): List<String> =
    getLinkAnnotations(0, length).filter { it.start < it.end }.map {
        text.substring(it.start, it.end)
    }

// Null where Compose can't say how far along it is.
private fun SemanticsConfiguration.range(): Range? {
    val told = getOrNull(SemanticsProperties.ProgressBarRangeInfo) ?: return null
    val (min, max) = told.range.start to told.range.endInclusive
    return Range(told.current, min, max).takeIf { min < max }
}

private fun ToggleableState.toggled() = when (this) {
    ToggleableState.On -> Toggled.On
    ToggleableState.Off -> Toggled.Off
    ToggleableState.Indeterminate -> Toggled.Mixed
}

private fun IntRect.area() = Area(left, top, right, bottom)

private fun SemanticsConfiguration.role(): Role? {
    val isFocusable = SemanticsProperties.Focused in this
    return when {
        // The keys can go there all the same.
        SemanticsProperties.HideFromAccessibility in this -> Role.Group.takeIf { isFocusable }
        SemanticsProperties.IsDialog in this -> Role.Dialog
        else -> getOrNull(SemanticsProperties.Role)?.named() ?: unnamed()
    }
}

private fun ComposeRole.named(): Role? = when (this) {
    ComposeRole.Button -> Role.Button
    ComposeRole.Checkbox -> Role.CheckBox
    ComposeRole.DropdownList -> Role.ComboBox
    ComposeRole.Image -> Role.Image
    ComposeRole.RadioButton -> Role.RadioButton
    ComposeRole.Switch -> Role.Switch
    ComposeRole.Tab -> Role.Tab
    else -> null
}

// By what it can do, then by what it says.
private fun SemanticsConfiguration.unnamed(): Role? = when {
    SemanticsProperties.Password in this -> Role.PasswordInput
    SemanticsProperties.EditableText in this -> Role.TextInput
    SemanticsActions.SetProgress in this -> Role.Slider
    SemanticsProperties.ProgressBarRangeInfo in this -> Role.ProgressIndicator
    SemanticsProperties.ToggleableState in this -> Role.CheckBox
    SemanticsProperties.LinkTestMarker in this -> Role.Link
    SemanticsActions.OnClick in this -> Role.Button
    SemanticsProperties.Heading in this -> Role.Heading
    // A label's text is its value, which leaves none for a state.
    texts().joined() != null && SemanticsProperties.StateDescription !in this -> Role.Label
    SemanticsProperties.StateDescription in this -> Role.Group
    SemanticsProperties.ContentDescription in this -> Role.Group
    SemanticsProperties.Focused in this -> Role.Group
    else -> null
}
