package io.github.playertwo1.promptlens.ui.components

import android.content.res.Configuration
import androidx.compose.ui.tooling.preview.Preview

/** Prévia nos dois temas. Cada componente usa esta anotação para mostrar claro e escuro. */
@Preview(name = "Claro", showBackground = true, uiMode = Configuration.UI_MODE_NIGHT_NO)
@Preview(name = "Escuro", showBackground = true, uiMode = Configuration.UI_MODE_NIGHT_YES)
annotation class LensPreviews
