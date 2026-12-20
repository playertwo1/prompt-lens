# QA — Fatia A3b (OCR, documentos e perguntas sobre imagens)

- **Testes unitários JVM (`Marco4IntegrationTest`)**: **PASS**
  - `a3b_mediaPipeline_ocrMasksSecretsEnforcesLimitsAndAttachImageCapability`: validado OCR via `OcrEngine`, máscara de segredos (`Secrets.redact`), limite de imagens, prévia obrigatória e bloqueio sem `Capability.AttachImage`.
- **Validação manual em dispositivo físico (OCR visual em capturas reais / PDF)**: **NOT_RUN**
