package io.github.playertwo1.promptlens.ui.theme

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.dp

@Immutable
data class LensShapes(
    val editor: Shape,
    val panel: Shape,
    val control: Shape,
)

val DefaultLensShapes = LensShapes(
    editor = RoundedCornerShape(21.dp),
    panel = RoundedCornerShape(26.dp),
    control = RoundedCornerShape(14.dp),
)
