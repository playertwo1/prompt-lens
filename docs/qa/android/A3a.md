# QA — Fatia A3a (Captura pontual, recorte e ocultação)

- **Testes unitários JVM (`Marco4IntegrationTest`)**: **PASS**
  - `a3a_capture_hidesOverlayAppliesCropAndMasksAndClearsOnRevoke`: validado que `CaptureSessionManager` oculta o balão durante a captura, aplica recorte (`CaptureRect`) e tarjas opacas, e limpa buffers imediatamente ao revogar consentimento.
- **Validação manual em dispositivo físico (`MediaProjection` / `FLAG_SECURE` / hardware)**: **NOT_RUN**
