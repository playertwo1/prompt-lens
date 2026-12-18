package io.github.playertwo1.promptlens.agent

import org.junit.Test

class LoginFlowTest {
    @Test
    fun onlyHttpsLoginUrlsAreAllowed() {
        assertTrue(LoginFlow.isAllowedLoginUrl("https://auth.exemplo.invalido/entrar?state=abc"))
        assertTrue(LoginFlow.isAllowedLoginUrl("HTTPS://auth.exemplo.invalido/"))
        assertFalse(LoginFlow.isAllowedLoginUrl("http://auth.exemplo.invalido/"))
        assertFalse(LoginFlow.isAllowedLoginUrl("intent://algo#Intent;end"))
        assertFalse(LoginFlow.isAllowedLoginUrl("javascript:alert(1)"))
        assertFalse(LoginFlow.isAllowedLoginUrl(""))
    }
}
