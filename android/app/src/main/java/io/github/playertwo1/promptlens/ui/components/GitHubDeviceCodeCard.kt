package io.github.playertwo1.promptlens.ui.components

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.LoginFlow
import io.github.playertwo1.promptlens.github.GitHubDeviceCodePrompt
import io.github.playertwo1.promptlens.ui.theme.LensTheme
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode

/**
 * Cartão compartilhado de login por código de dispositivo do GitHub (Ajustes e Projetos).
 * Permite copiar o código com um toque ou por seleção de texto, valida a URL de verificação
 * com [LoginFlow.isAllowedLoginUrl] e exibe erros inline em [LensNote] se a URL for insegura
 * ou se nenhum navegador puder abrir o endereço.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun GitHubDeviceCodeCard(
    prompt: GitHubDeviceCodePrompt,
    onCancel: () -> Unit,
    modifier: Modifier = Modifier,
    onOpenBrowser: ((String) -> Boolean)? = null,
    showProgress: Boolean = false,
) {
    val context = LocalContext.current
    val colors = LensTheme.colors
    var codeCopied by remember { mutableStateOf(false) }
    var browserErrorRes by remember { mutableStateOf<Int?>(null) }

    LaunchedEffect(prompt.userCode, prompt.verificationUri) {
        codeCopied = false
        browserErrorRes = null
    }

    val isSafeVerificationUrl = LoginFlow.isAllowedLoginUrl(prompt.verificationUri)
    val copyCodeLabel = stringResource(R.string.github_device_copy_code)
    val openBrowserAction: (String) -> Boolean = onOpenBrowser ?: { url -> LoginFlow.openBrowser(context, url) }
    val copyUserCode = {
        val clipboard = context.getSystemService(ClipboardManager::class.java)
        clipboard?.setPrimaryClip(ClipData.newPlainText(copyCodeLabel, prompt.userCode))
        codeCopied = true
    }

    val inlineErrorRes = when {
        !isSafeVerificationUrl -> R.string.github_device_invalid_url
        else -> browserErrorRes
    }

    LensCard(modifier = modifier) {
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(
                text = stringResource(R.string.github_device_code_instructions),
                style = LensTheme.type.body,
                color = colors.text,
            )
            SelectionContainer {
                Box(
                    modifier = Modifier
                        .defaultMinSize(minHeight = 48.dp)
                        .clickable(
                            role = Role.Button,
                            onClickLabel = copyCodeLabel,
                            onClick = copyUserCode,
                        ),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    Text(
                        text = prompt.userCode,
                        style = LensTheme.type.title.copy(fontFamily = FontFamily.Monospace),
                        color = colors.text,
                    )
                }
            }
            LensCaption(
                text = stringResource(R.string.github_device_url_label, prompt.verificationUri),
            )
            LensCaption(
                text = stringResource(R.string.github_device_code_waiting),
            )
            if (showProgress) {
                LensProgress(fraction = null)
            }
            if (inlineErrorRes != null) {
                LensNote(
                    text = stringResource(inlineErrorRes),
                    borderColor = colors.error,
                )
            }
            FlowRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                LensSecondaryButton(
                    text = stringResource(
                        if (codeCopied) {
                            R.string.github_device_code_copied
                        } else {
                            R.string.github_device_copy_code
                        },
                    ),
                    onClick = copyUserCode,
                    fillMaxWidth = false,
                )
                LensPrimaryButton(
                    text = stringResource(R.string.github_device_open_browser),
                    onClick = {
                        if (!isSafeVerificationUrl) {
                            browserErrorRes = R.string.github_device_invalid_url
                        } else {
                            val opened = openBrowserAction(prompt.verificationUri)
                            browserErrorRes = if (opened) null else R.string.failure_browser
                        }
                    },
                    enabled = isSafeVerificationUrl,
                    fillMaxWidth = false,
                )
            }
            TextButton(onClick = onCancel) {
                Text(
                    text = stringResource(R.string.github_device_cancel),
                    color = colors.textSecondary,
                )
            }
        }
    }
}

@LensPreviews
@Composable
private fun GitHubDeviceCodeCardPreview() {
    PromptLensTheme(mode = ThemeMode.System) {
        GitHubDeviceCodeCard(
            prompt = GitHubDeviceCodePrompt(
                deviceCode = "preview-device",
                userCode = "ABCD-1234",
                verificationUri = "https://github.com/login/device",
                expiresInSeconds = 900,
                intervalSeconds = 5,
            ),
            onCancel = {},
            modifier = Modifier.padding(16.dp),
            showProgress = true,
        )
    }
}
