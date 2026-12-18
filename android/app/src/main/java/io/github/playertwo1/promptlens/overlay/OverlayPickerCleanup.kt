package io.github.playertwo1.promptlens.overlay

import android.app.ActivityManager
import android.content.Context
import android.os.Build
import android.os.Process
import io.github.playertwo1.promptlens.agent.SessionStore

/**
 * Detecta e limpa um seletor de documentos abandonado (quando o usuário sai do seletor por Início
 * ou troca de app, ou ao abrir o [io.github.playertwo1.promptlens.MainActivity] ou religar o balão).
 * Não exige permissões novas nem polling permanente.
 */
object OverlayPickerCleanup {
    fun hasPickerTask(context: Context, expectedTaskId: Int? = null): Boolean {
        val am = context.getSystemService(ActivityManager::class.java) ?: return false
        return am.appTasks.any { isPickerTask(it.taskInfo, expectedTaskId) }
    }

    /**
     * Verdadeiro enquanto a tarefa do seletor está visível na tela (inclusive sobre rotações ou
     * com "Não manter atividades" destruindo a Activity por trás do DocumentsUI).
     */
    fun isPickerTaskVisible(context: Context, expectedTaskId: Int? = null): Boolean {
        val am = context.getSystemService(ActivityManager::class.java) ?: return false
        val task = am.appTasks.firstOrNull { isPickerTask(it.taskInfo, expectedTaskId) } ?: return false
        val info = task.taskInfo ?: return false
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            return info.isVisible
        }
        val myPid = Process.myPid()
        val importance = am.runningAppProcesses
            ?.firstOrNull { it.pid == myPid }
            ?.importance
            ?: return false
        return importance == ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
    }

    /**
     * Encerra a tarefa do seletor abandonado, apaga a conversa vazia criada para ele (se houver)
     * mantendo o rascunho intacto, e devolve [OverlayGate.pickerVisible] para falso.
     */
    fun abandonPicker(context: Context, sessions: SessionStore?) {
        val active = OverlayGate.currentActivePicker()
        val am = context.getSystemService(ActivityManager::class.java)
        am?.appTasks?.forEach { task ->
            if (isPickerTask(task.taskInfo, active?.taskId)) {
                runCatching { task.finishAndRemoveTask() }
            }
        }
        if (active != null && active.deleteIfEmptyOnCancel && !active.importInFlight) {
            sessions?.deleteSessionIfEmpty(active.sessionId)
        }
        OverlayGate.setPickerVisible(false)
    }

    private fun isPickerTask(
        info: ActivityManager.RecentTaskInfo?,
        expectedTaskId: Int?,
    ): Boolean {
        if (info == null) return false
        val currentTaskId = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            info.taskId
        } else {
            @Suppress("DEPRECATION")
            info.id
        }
        if (expectedTaskId != null && currentTaskId == expectedTaskId) return true
        return info.baseIntent.component?.className == OverlayDocumentPickerActivity::class.java.name
    }
}
