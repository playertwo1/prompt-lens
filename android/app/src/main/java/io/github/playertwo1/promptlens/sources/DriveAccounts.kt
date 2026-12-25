package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AndroidVaultKeys
import io.github.playertwo1.promptlens.agent.KeystoreBlobStore
import io.github.playertwo1.promptlens.agent.VaultKeys
import io.github.playertwo1.promptlens.agent.decodeVaultAccounts
import io.github.playertwo1.promptlens.agent.encodeVaultAccounts
import io.github.playertwo1.promptlens.agent.str
import java.io.File
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Conta Google que autorizou documentos. O e-mail só sai do cofre para renovar o acesso. */
data class DriveAccount(val id: String, val name: String, val email: String) {
    val ref: AccountRef get() = AccountRef(PROVIDER_ID, id)

    override fun toString(): String = "DriveAccount(***)"

    companion object {
        const val PROVIDER_ID = "google-drive"
    }
}

/** Contas Google conectadas. Nenhum token passa por aqui: eles ficam com o Google Play Services. */
interface DriveAccounts {
    suspend fun all(): List<DriveAccount>
    suspend fun save(account: DriveAccount)
    suspend fun remove(id: String)
}

/** Contas em arquivo cifrado pelo Android Keystore, fora do backup. */
class KeystoreDriveAccounts internal constructor(
    dir: File,
    keys: VaultKeys,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
) : DriveAccounts {
    constructor(dir: File) : this(dir, AndroidVaultKeys("promptlens_drive_accounts_v1"))

    private val blob = KeystoreBlobStore<List<DriveAccount>>(
        file = File(dir, "drive_accounts.bin"),
        keys = keys,
        aad = "promptlens.drive.accounts|v1",
        label = "cofre de contas do Drive",
        encode = { list ->
            encodeVaultAccounts(list) { account ->
                buildJsonObject {
                    put("id", account.id)
                    put("name", account.name)
                    put("email", account.email)
                }
            }
        },
        decode = { text -> decodeVaultAccounts(text) { DriveAccount(it.str("id"), it.str("name"), it.str("email")) } },
        dispatcher = dispatcher,
        cacheInMemory = true,
    )

    override suspend fun all(): List<DriveAccount> = blob.read().orEmpty()

    override suspend fun save(account: DriveAccount) =
        blob.update { current -> current.orEmpty().filterNot { it.id == account.id } + account }

    override suspend fun remove(id: String) = blob.updateIfPresent { current -> current.filterNot { it.id == id } }
}
