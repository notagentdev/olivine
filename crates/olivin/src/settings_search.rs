//! The settings page "Search".

use gpui::{Context, Div, Window, div, prelude::*, px};
use olivin_core::VaultPath;
use olivin_extract::Ocr;
use olivin_index::{FieldWeights, Recency};
use olivin_ui::{FONT_UI_SMALLER, theme};

use super::{FieldId, Item, SettingsEvent, SettingsView, button_group};
use crate::settings::{MAX_WEIGHT, WEIGHTS};

pub(super) enum Download {
    Idle,
    Confirm,
    Progress(u64),
    Failed(String),
}

pub(super) fn weight_text(mut weights: FieldWeights, key: &str) -> String {
    WEIGHTS.into_iter().find(|w| w.key == key).map(|w| (w.field)(&mut weights).to_string()).unwrap_or_default()
}

impl SettingsView {
    fn save_search(&self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Search(self.search.clone()));
        cx.notify();
    }

    pub(super) fn commit_search(&mut self, id: FieldId, text: &str, cx: &mut Context<Self>) {
        let valid = match id {
            FieldId::Weight(key) => {
                if let Some(weight) = WEIGHTS.into_iter().find(|w| w.key == key)
                    && let Ok(value) = text.trim().parse::<u16>()
                    && value <= MAX_WEIGHT
                {
                    *(weight.field)(&mut self.search.weights) = value;
                    self.sync_field(id, &value.to_string(), cx);
                    true
                } else {
                    false
                }
            }
            FieldId::Downranked => {
                let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
                if let Some(folders) =
                    lines.map(|line| VaultPath::new(line).map(String::from)).collect::<Option<Vec<_>>>()
                {
                    self.search.boosts.downranked = folders;
                    true
                } else {
                    false
                }
            }
            _ => return,
        };
        if valid {
            self.errors.remove(&id);
            self.save_search(cx);
        } else {
            self.errors.insert(id);
            cx.notify();
        }
    }

    fn reset_weights(&mut self, cx: &mut Context<Self>) {
        self.search.weights = FieldWeights::default();
        for weight in WEIGHTS {
            let id = FieldId::Weight(weight.key);
            self.errors.remove(&id);
            self.sync_field(id, &weight_text(self.search.weights, weight.key), cx);
        }
        self.save_search(cx);
    }

    fn toggle_images(&mut self, cx: &mut Context<Self>) {
        if !self.search.images && !self.ocr_dir.as_deref().is_some_and(Ocr::present) {
            self.download = Download::Confirm;
            cx.notify();
        } else {
            self.search.images = !self.search.images;
            self.download = Download::Idle;
            self.save_search(cx);
        }
    }

    fn download_models(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.ocr_dir.clone() else {
            self.download = Download::Failed("The app data folder is unavailable.".into());
            cx.notify();
            return;
        };
        self.download = Download::Progress(0);
        cx.notify();
        let (send, receive) = async_channel::bounded(1);
        let task = cx.background_spawn(async move {
            Ocr::download(&dir, &|done, total| {
                let _ = send.try_send(done * 100 / total.max(1));
            })
        });
        cx.spawn(async move |this, cx| {
            while let Ok(percent) = receive.recv().await {
                this.update(cx, |view, cx| {
                    view.download = Download::Progress(percent);
                    cx.notify();
                })
                .ok();
            }
            let result = task.await;
            this.update(cx, |view, cx| match result {
                Ok(()) => {
                    view.search.images = true;
                    view.download = Download::Idle;
                    view.save_search(cx);
                }
                Err(error) => {
                    view.download = Download::Failed(error.to_string());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn picture_control(&self, cx: &mut Context<Self>) -> Div {
        let control = div().flex().flex_col().items_end().gap_1().text_size(FONT_UI_SMALLER);
        match &self.download {
            Download::Confirm => {
                control.child("Download the text recognition models (12 MB)?").child(button_group(vec![
                    self.button("settings-ocr-download", "Download", false, |this, _, cx| this.download_models(cx), cx),
                    self.button(
                        "settings-ocr-cancel",
                        "Cancel",
                        false,
                        |this, _, cx| {
                            this.download = Download::Idle;
                            cx.notify();
                        },
                        cx,
                    ),
                ]))
            }
            Download::Progress(percent) => control.child(format!("Downloading… {percent}%")),
            state => {
                let control = control.child(self.switch(
                    "settings-search-images",
                    self.search.images,
                    |this, _, cx| this.toggle_images(cx),
                    cx,
                ));
                if let Download::Failed(error) = state {
                    control.child(
                        crate::named(div(), "settings-ocr-error").text_color(theme(cx).error).child(error.clone()),
                    )
                } else {
                    control
                }
            }
        }
    }

    pub(super) fn search_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        let recency =
            [(Recency::Off, "Off"), (Recency::Day, "Day"), (Recency::Week, "Week"), (Recency::Month, "Month")]
                .into_iter()
                .map(|(value, label)| {
                    self.button(
                        &format!("settings-recency-{label}"),
                        label,
                        self.search.boosts.recency == value,
                        move |this, _, cx| {
                            this.search.boosts.recency = value;
                            this.save_search(cx);
                        },
                        cx,
                    )
                })
                .collect();
        let mut items = vec![
            Item::row(
                "search-typos",
                "Tolerate typos",
                "Find words with similar spellings.",
                self.switch(
                    "settings-search-typos",
                    self.search.typos,
                    |this, _, cx| {
                        this.search.typos = !this.search.typos;
                        this.save_search(cx);
                    },
                    cx,
                ),
            ),
            Item::Heading("Field weights"),
            Item::row(
                "search-reset",
                "Search weights",
                "Reset to defaults for all eight fields.",
                self.button(
                    "settings-search-reset",
                    "Reset to defaults",
                    false,
                    |this, _, cx| this.reset_weights(cx),
                    cx,
                ),
            ),
        ];
        items.extend(WEIGHTS.map(|weight| {
            Item::row(
                weight.key,
                weight.title,
                "Search weight from 0 to 20.",
                self.field(FieldId::Weight(weight.key), window, cx).w(px(72.)),
            )
        }));
        items.extend([
            Item::Heading("Ranking"),
            Item::row(
                "search-recency",
                "Rank recent notes higher",
                "Give more weight to recently changed notes.",
                button_group(recency),
            ),
            Item::row(
                "search-downranked",
                "Downranked folders",
                "One folder per line, relative to the vault.",
                self.field(FieldId::Downranked, window, cx).h(px(100.)).overflow_hidden(),
            ),
            Item::Heading("Other files"),
            Item::row(
                "search-pdf",
                "Search in PDF files",
                "Include the text of PDF documents.",
                self.switch(
                    "settings-search-pdf",
                    self.search.pdf,
                    |this, _, cx| {
                        this.search.pdf = !this.search.pdf;
                        this.save_search(cx);
                    },
                    cx,
                ),
            ),
            Item::row(
                "search-office",
                "Search in Word and Excel files",
                "Include document and spreadsheet text.",
                self.switch(
                    "settings-search-office",
                    self.search.office,
                    |this, _, cx| {
                        this.search.office = !this.search.office;
                        this.save_search(cx);
                    },
                    cx,
                ),
            ),
            Item::row(
                "search-images",
                "Search text in pictures",
                "Recognize text in images locally.",
                self.picture_control(cx),
            ),
        ]);
        items
    }
}
