package io.github.playertwo1.promptlens.integration

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme

/**
 * Activity dedicada para `ACTION_PROCESS_TEXT` (fatia A2a).
 * Respeita `EXTRA_PROCESS_TEXT_READONLY` e nunca substitui sem confirmação explícita.
 */
class ProcessTextActivity : ComponentActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val hasReadOnlyExtra = intent?.hasExtra(Intent.EXTRA_PROCESS_TEXT_READONLY) == true
        val readOnlyExtra = if (hasReadOnlyExtra) {
            intent.getBooleanExtra(Intent.EXTRA_PROCESS_TEXT_READONLY, true)
        } else {
            null
        }
        val request = ProcessTextCoordinator.parseIntent(
            action = intent?.action,
            mimeType = intent?.type,
            text = intent?.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT),
            readOnlyExtra = readOnlyExtra,
        )

        if (request == null) {
            setResult(Activity.RESULT_CANCELED)
            finish()
            return
        }

        setContent {
            PromptLensTheme {
                var previewText by remember { mutableStateOf(request.text) }
                Surface(modifier = Modifier.fillMaxWidth().padding(16.dp)) {
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Text(
                            text = stringResource(R.string.process_text_title),
                            style = MaterialTheme.typography.titleMedium,
                        )
                        Text(
                            text = previewText,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        if (request.readOnly) {
                            Text(
                                text = stringResource(R.string.process_text_readonly_hint),
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedButton(onClick = {
                                setResult(Activity.RESULT_CANCELED)
                                finish()
                            }) {
                                Text(stringResource(R.string.action_cancel))
                            }
                            OutlinedButton(onClick = {
                                val clipboard = getSystemService(ClipboardManager::class.java)
                                clipboard?.setPrimaryClip(ClipData.newPlainText("PromptLens", previewText))
                                setResult(Activity.RESULT_CANCELED)
                                finish()
                            }) {
                                Text(stringResource(R.string.action_copy))
                            }
                            if (!request.readOnly) {
                                Button(onClick = {
                                    when (val outcome = ProcessTextCoordinator.confirmReplace(request, previewText, confirmedByUser = true)) {
                                        is ProcessTextOutcome.Replace -> {
                                            val resultIntent = Intent().putExtra(Intent.EXTRA_PROCESS_TEXT, outcome.replacementText)
                                            setResult(Activity.RESULT_OK, resultIntent)
                                        }
                                        else -> setResult(Activity.RESULT_CANCELED)
                                    }
                                    finish()
                                }) {
                                    Text(stringResource(R.string.action_replace))
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
