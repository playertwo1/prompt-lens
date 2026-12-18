package io.github.playertwo1.promptlens;

import android.content.ContentProvider;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import androidx.annotation.NonNull;
import androidx.annotation.Nullable;
import androidx.test.platform.app.InstrumentationRegistry;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Provedor de conteúdo exclusivo de androidTest, em Java puro (sem dependência do stdlib Kotlin no
 * processo `.test`), para exercitar ContentResolverAttachmentSource e AttachmentReader sem depender
 * do app Arquivos.
 */
public final class TestAttachmentProvider extends ContentProvider {
    public static final String AUTHORITY = "com.example.promptlens.testdocs";
    private static final Uri BASE_URI = Uri.parse("content://" + AUTHORITY);
    private static final ConcurrentHashMap<String, Entry> FILES = new ConcurrentHashMap<>();
    private static final Set<String> REVOKED = ConcurrentHashMap.newKeySet();

    private static final class Entry {
        final String name;
        final byte[] bytes;

        Entry(String name, byte[] bytes) {
            this.name = name;
            this.bytes = bytes;
        }
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Nullable
    @Override
    public Bundle call(@NonNull String method, @Nullable String arg, @Nullable Bundle extras) {
        switch (method) {
            case "put": {
                if (arg == null || extras == null) return null;
                String name = extras.getString("name");
                String content = extras.getString("content");
                if (name == null || content == null) return null;
                REVOKED.remove(arg);
                FILES.put(arg, new Entry(name, content.getBytes(StandardCharsets.UTF_8)));
                break;
            }
            case "remove":
                if (arg != null) FILES.remove(arg);
                break;
            case "revoke":
                if (arg != null) REVOKED.add(arg);
                break;
            case "clear":
                FILES.clear();
                REVOKED.clear();
                break;
            default:
                return null;
        }
        return Bundle.EMPTY;
    }

    @Nullable
    @Override
    public Cursor query(
        @NonNull Uri uri,
        @Nullable String[] projection,
        @Nullable String selection,
        @Nullable String[] selectionArgs,
        @Nullable String sortOrder
    ) {
        String key = uri.getLastPathSegment();
        if (key == null) return null;
        Entry entry = FILES.get(key);
        if (entry == null) return null;
        String[] cols = projection != null ? projection : new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
        MatrixCursor cursor = new MatrixCursor(cols);
        Object[] row = new Object[cols.length];
        for (int i = 0; i < cols.length; i++) {
            String col = cols[i];
            if (OpenableColumns.DISPLAY_NAME.equals(col)) {
                row[i] = entry.name;
            } else if (OpenableColumns.SIZE.equals(col)) {
                row[i] = (long) entry.bytes.length;
            }
        }
        cursor.addRow(row);
        return cursor;
    }

    @NonNull
    @Override
    public String getType(@NonNull Uri uri) {
        return "text/plain";
    }

    @Nullable
    @Override
    public ParcelFileDescriptor openFile(@NonNull Uri uri, @NonNull String mode) throws FileNotFoundException {
        String key = uri.getLastPathSegment();
        if (key == null) throw new FileNotFoundException("Sem segmento");
        if (REVOKED.contains(key)) throw new SecurityException("Acesso revogado no teste");
        Entry entry = FILES.get(key);
        if (entry == null) throw new FileNotFoundException("Arquivo removido no teste");
        if (getContext() == null) throw new FileNotFoundException("Sem context");
        File cacheDir = getContext().getCacheDir();
        try {
            File temp = File.createTempFile("test-att-", ".txt", cacheDir);
            try (FileOutputStream out = new FileOutputStream(temp)) {
                out.write(entry.bytes);
            }
            return ParcelFileDescriptor.open(temp, ParcelFileDescriptor.MODE_READ_ONLY);
        } catch (IOException e) {
            throw new FileNotFoundException("Erro criando arquivo temporario");
        }
    }

    @Nullable
    @Override
    public Uri insert(@NonNull Uri uri, @Nullable ContentValues values) {
        return null;
    }

    @Override
    public int delete(@NonNull Uri uri, @Nullable String selection, @Nullable String[] selectionArgs) {
        return 0;
    }

    @Override
    public int update(
        @NonNull Uri uri,
        @Nullable ContentValues values,
        @Nullable String selection,
        @Nullable String[] selectionArgs
    ) {
        return 0;
    }

    private static ContentResolver resolver() {
        return InstrumentationRegistry.getInstrumentation().getTargetContext().getContentResolver();
    }

    public static Uri put(String key, String displayName, String content) {
        Bundle extras = new Bundle();
        extras.putString("name", displayName);
        extras.putString("content", content);
        resolver().call(BASE_URI, "put", key, extras);
        return Uri.parse("content://" + AUTHORITY + "/" + key);
    }

    public static void remove(String key) {
        resolver().call(BASE_URI, "remove", key, null);
    }

    public static void revoke(String key) {
        resolver().call(BASE_URI, "revoke", key, null);
    }

    public static void clear() {
        resolver().call(BASE_URI, "clear", null, null);
    }
}
