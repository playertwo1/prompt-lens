use super::*;
use gpui::Context;
use promptlens_core::attachments::{
    AttachmentError, AttachmentStore, MAX_IMAGES, SavedAttachment, read_attachment_file,
};
use promptlens_core::storage::Storage;
use std::path::PathBuf;

impl AppState {
    // ------------------------------------------------------------------------------------
    // Anexos
    // ------------------------------------------------------------------------------------

    pub(super) fn attached_image_count(&self) -> usize {
        self.attachments.iter().filter(|a| a.is_image()).count()
    }

    pub fn add_attachment_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let existing_images = self.attached_image_count();
        self.run_bg(
            cx,
            move |b| ingest_attachment_paths(&b.storage, &paths, existing_images),
            |state, result, cx| state.finish_attach(result, cx),
        );
    }

    pub fn add_attachment_bytes(&mut self, name: String, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let existing_images = self.attached_image_count();
        self.run_bg(
            cx,
            move |b| ingest_attachment_bytes(&b.storage, &name, &bytes, existing_images),
            |state, result, cx| state.finish_attach(result, cx),
        );
    }

    pub(super) fn apply_attach_result(
        &mut self,
        result: Result<Vec<SavedAttachment>, AttachmentError>,
    ) -> Result<(), (AttachmentError, Vec<SavedAttachment>)> {
        match result {
            Ok(saved) => {
                let incoming_images = saved.iter().filter(|a| a.is_image()).count();
                if incoming_images > 0
                    && self.attached_image_count().saturating_add(incoming_images) > MAX_IMAGES
                {
                    return Err((AttachmentError::TooManyImages, saved));
                }
                self.attachments.extend(saved);
                Ok(())
            }
            Err(error) => Err((error, Vec::new())),
        }
    }

    pub(super) fn finish_attach(
        &mut self,
        result: Result<Vec<SavedAttachment>, AttachmentError>,
        cx: &mut Context<Self>,
    ) {
        match self.apply_attach_result(result) {
            Ok(()) => {
                cx.notify();
            }
            Err((error, rejected)) => {
                if !rejected.is_empty() {
                    self.run_bg(
                        cx,
                        move |b| remove_rejected_attachments(&b.storage, &rejected),
                        |_, (), _| {},
                    );
                }
                eprintln!("PromptLens: attachment failed: {error}");
                let text = crate::i18n::format_attachment_error(self.lang, &error);
                self.notify_user(text, cx);
            }
        }
    }

    pub fn remove_attachment(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.attachments.len() {
            let removed = self.attachments.remove(index);
            self.run_bg(
                cx,
                move |b| AttachmentStore::new(&b.storage).remove(&removed),
                |_, _, _| {},
            );
            cx.notify();
        }
    }
}

pub(super) fn ingest_attachment_paths(
    storage: &Storage,
    paths: &[PathBuf],
    existing_images: usize,
) -> Result<Vec<SavedAttachment>, AttachmentError> {
    let store = AttachmentStore::new(storage);
    let mut files = Vec::new();
    for path in paths {
        if !path.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .map_or_else(|| "attachment".into(), |n| n.to_string_lossy().into_owned());
        let bytes = read_attachment_file(path)?;
        files.push((name, bytes));
    }
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    store.save_all_with_existing_images(&refs, existing_images)
}

pub(super) fn ingest_attachment_bytes(
    storage: &Storage,
    name: &str,
    bytes: &[u8],
    existing_images: usize,
) -> Result<Vec<SavedAttachment>, AttachmentError> {
    AttachmentStore::new(storage)
        .save_with_existing_images(name, bytes, existing_images)
        .map(|a| vec![a])
}

pub(super) fn remove_rejected_attachments(storage: &Storage, rejected: &[SavedAttachment]) {
    let store = AttachmentStore::new(storage);
    for item in rejected {
        store.remove(item);
    }
}
