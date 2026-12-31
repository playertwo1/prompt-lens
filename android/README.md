# PromptLens Android

Projeto Android do PromptLens V2 (`io.github.playertwo1.promptlens`), independente do workspace Cargo. Esta fase (A1.1 a A1.3) entrega a base de build, o tema, os componentes e a identidade do ícone. As telas reais vêm nas fatias seguintes.

## Versões validadas

| Item | Versão |
|---|---|
| JDK | 21 (`JAVA_HOME`, `jdk-21.0.12.1+1`). Atenção: `~/.gradle/gradle.properties` desta máquina define `org.gradle.java.home` para o JDK 17, e esse valor prevalece no daemon. Ambos atendem ao AGP 9 |
| Gradle Wrapper | 9.3.1 (`gradle/wrapper`) |
| Android Gradle Plugin | 9.1.1 (Kotlin embutido) |
| Kotlin / plugin Compose | 2.2.10 (`org.jetbrains.kotlin.plugin.compose`) |
| compileSdk / targetSdk | 37 (platforma `android-37.0`, build-tools 37.0.0) |
| minSdk | 26 |
| Compose BOM | 2026.12.00 |
| activity-compose / lifecycle / navigation-compose / savedstate | 1.12.4 / 2.10.0 / 2.9.8 / 1.5.0 |
| kotlinx-serialization-json / kotlinx-coroutines | 1.9.0 / 1.10.2 |
| Testes | junit 4.13.2, kotlinx-coroutines-test 1.10.2, androidx.test runner 1.7.0, ext junit 1.3.0, compose ui-test-junit4 (BOM) |

Versões em `gradle/libs.versions.toml`. Não há cor dinâmica: a paleta vem sempre de `ui/theme`.

## Comandos

Execute a partir de `android/` no PowerShell ou no Git Bash:

```bash
./gradlew :core:test :codex:test :app:testDebugUnitTest :app:lintDebug :app:assembleDebug :app:assembleRelease --console=plain
./gradlew.bat :core:test :codex:test :app:testDebugUnitTest :app:lintDebug :app:assembleDebug :app:assembleRelease --console=plain
```

- Debug: `io.github.playertwo1.promptlens.debug`, com `applicationIdSuffix ".debug"`.
- Release: R8 e `shrinkResources` ligados. Sem variáveis de assinatura, o build gera `app-release-unsigned.apk`. Para assinar localmente, forneça `ANDROID_KEYSTORE_PATH`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` e `ANDROID_KEY_PASSWORD` (como propriedades Gradle ou variáveis de ambiente).
- Publicação: criar e enviar a tag `android-vX.Y.Z` (com `versionName = "X.Y.Z"` em `android/app/build.gradle.kts`) dispara `.github/workflows/android-release.yml`, que executa testes, lint (`lintDebug` e `lintRelease`), `hygiene.yml`, assina o APK com os secrets `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` e `ANDROID_KEY_PASSWORD`, gera `SHA256SUMS.txt`, emite build provenance e publica no GitHub Releases.
- Regenerar os ícones a partir de `assets/promptlens-icon.png` (não altera `assets/`):

```bash
python -I tools/gerar_icones.py app/src/main/res <pasta_de_previas>
```

## Estrutura

- `app/src/main/java/io/github/playertwo1/promptlens/`: `MainActivity` (edge-to-edge, só ícone e nome), `ui/theme/` (`PromptLensTheme`, `ThemeMode`, `LensTheme.colors|type|shapes`) e `ui/components/` (botões, ícone, chip, segmentado, cartão, linha de lista e campo de editor, todos com prévias claro e escuro).
- `app/src/test/`: `LensThemeTest` confere as cores dos dois temas, o mapeamento para o ColorScheme, os raios e a escala tipográfica contra a tabela de `docs/design/android/README.md`.
- `app/src/main/res/font/`: Inter 4.001 (Regular, SemiBold, Bold) e JetBrains Mono 2.304 (variável, instância 400) e Familjen Grotesk 2.002 (SemiBold, subconjunto latino, só nos títulos). Cada arquivo tem menos de 500 KB, então Inter e JetBrains Mono não têm subset.
- `licenses/`: textos OFL-1.1 de Inter (The Inter Project Authors), JetBrains Mono e Familjen Grotesk.
- `app/src/main/res/mipmap-anydpi/` e `drawable-nodpi/`: ícone adaptativo (fundo `#17171C`, primeiro plano e monocromático de 432 px). A lente ocupa cerca de 52% da largura do canvas, dentro da zona segura de 66/108 dp.
- `mipmap-mdpi` a `mipmap-xxxhdpi`: legados quadrados (o arquivo original reduzido) e redondos (disco com a lente).
- `drawable/ic_lens.xml` (balão e tela inicial) e `drawable/ic_stat_lens.xml` (notificação): silhuetas vetoriais simplificadas, com anéis e estrela.
- `res/values` (pt-BR, padrão) e `res/values-en`: textos. Os textos de prévia são de exemplo.
- Backup: `allowBackup="false"`, `fullBackupContent="false"` e `dataExtractionRules` excluindo todo o diretório.

## Lint (0 erros, 13 avisos)

Nenhuma regra foi desligada e nenhum baseline foi criado. Avisos restantes:

- Versões mais novas disponíveis (Gradle 9.9.4, AGP 9.5.3, Kotlin 2.5.0 e bibliotecas): mantidas as versões validadas por build.
- `IconXmlAndPng` (2): os legados PNG existem por contrato. Com minSdk 26, o sistema usa o adaptativo.
- `UnusedResources` (`ic_stat_lens`): será usado pela primeira notificação.
