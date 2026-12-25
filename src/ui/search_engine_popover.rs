use std::cell::RefCell;
use std::rc::Rc;

use gtk4::gdk::Key;
use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Button, EventControllerKey, Label, Orientation, Popover, Separator};

use crate::browser::search_engines::picker_engines;

type SelectCallback = Rc<RefCell<Option<Box<dyn Fn(&str)>>>>;

pub struct SearchEnginePopover {
    popover: Popover,
    on_select: SelectCallback,
    badges: RefCell<Vec<(String, Label)>>,
}

impl SearchEnginePopover {
    pub fn new() -> Rc<Self> {
        let popover = Popover::new();
        popover.set_autohide(true);
        popover.add_css_class("take-search-engine-popover");
        if !libadwaita::StyleManager::default().is_dark() {
            popover.add_css_class("light-mode");
        }

        // Dismiss on system keys (Alt, Super, Alt+Tab)
        let key_ctrl = EventControllerKey::new();
        key_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let pop_weak = popover.downgrade();
        key_ctrl.connect_key_pressed(move |_, keyval, _, modifiers| {
            if keyval == Key::Alt_L
                || keyval == Key::Alt_R
                || keyval == Key::Super_L
                || keyval == Key::Super_R
                || (keyval == Key::Tab && modifiers.contains(gtk4::gdk::ModifierType::ALT_MASK))
            {
                if let Some(p) = pop_weak.upgrade() {
                    p.popdown();
                }
            }
            glib::Propagation::Proceed
        });
        popover.add_controller(key_ctrl);

        let root = GtkBox::new(Orientation::Vertical, 4);
        root.set_size_request(310, -1);
        root.set_margin_top(8);
        root.set_margin_bottom(8);
        root.set_margin_start(8);
        root.set_margin_end(8);

        // Header
        let header_box = GtkBox::new(Orientation::Vertical, 2);
        header_box.set_margin_start(4);
        header_box.set_margin_end(4);
        header_box.set_margin_top(2);
        header_box.set_margin_bottom(4);

        let title = Label::builder()
            .label(crate::i18n::tr("header.one_off_search_title"))
            .halign(gtk4::Align::Start)
            .css_classes(["take-search-engine-title"])
            .build();

        let subtitle = Label::builder()
            .label(crate::i18n::tr("header.one_off_search_subtitle"))
            .halign(gtk4::Align::Start)
            .css_classes(["take-search-engine-subtitle"])
            .build();

        header_box.append(&title);
        header_box.append(&subtitle);
        root.append(&header_box);

        let sep = Separator::new(Orientation::Horizontal);
        sep.add_css_class("take-popover-sep");
        root.append(&sep);

        // Engines list
        let list_box = GtkBox::new(Orientation::Vertical, 2);
        list_box.set_margin_top(4);
        list_box.set_margin_bottom(4);

        let on_select = Rc::new(RefCell::new(None::<Box<dyn Fn(&str)>>));
        let mut badges = Vec::new();

        for engine in picker_engines() {
            let item_btn = Button::builder()
                .css_classes(["flat", "take-engine-item"])
                .build();

            let item_box = GtkBox::new(Orientation::Horizontal, 10);
            item_box.set_hexpand(true);
            item_box.set_valign(gtk4::Align::Center);

            let lang = crate::i18n::current_language();

            // Monogram avatar badge
            let avatar = Label::builder()
                .label(engine.localized_monogram(lang))
                .css_classes(["take-engine-avatar"])
                .halign(gtk4::Align::Center)
                .valign(gtk4::Align::Center)
                .build();
            item_box.append(&avatar);

            // Labels
            let text_box = GtkBox::new(Orientation::Vertical, 1);
            text_box.set_hexpand(true);
            text_box.set_valign(gtk4::Align::Center);

            let name_label = Label::builder()
                .label(engine.localized_name(lang))
                .halign(gtk4::Align::Start)
                .css_classes(["take-engine-item-name"])
                .build();

            let desc_text = match lang {
                crate::i18n::UiLanguage::Ru => engine.description_ru,
                crate::i18n::UiLanguage::En => engine.description_en,
            };
            let desc_label = Label::builder()
                .label(desc_text)
                .halign(gtk4::Align::Start)
                .css_classes(["take-engine-item-desc"])
                .build();

            text_box.append(&name_label);
            text_box.append(&desc_label);
            item_box.append(&text_box);

            // Default badge (hidden by default, toggled via set_default_engine)
            let badge = Label::builder()
                .label(crate::i18n::tr("header.default_engine_badge"))
                .css_classes(["take-engine-badge"])
                .halign(gtk4::Align::End)
                .valign(gtk4::Align::Center)
                .visible(false)
                .build();
            item_box.append(&badge);
            badges.push((engine.id.to_string(), badge));

            item_btn.set_child(Some(&item_box));

            let engine_id = engine.id;
            let on_select_cb = Rc::clone(&on_select);
            let pop_weak = popover.downgrade();
            item_btn.connect_clicked(move |_| {
                if let Some(p) = pop_weak.upgrade() {
                    p.popdown();
                }
                if let Some(ref cb) = *on_select_cb.borrow() {
                    cb(engine_id);
                }
            });

            list_box.append(&item_btn);
        }

        root.append(&list_box);

        popover.set_child(Some(&root));

        Rc::new(Self {
            popover,
            on_select,
            badges: RefCell::new(badges),
        })
    }

    pub fn popover(&self) -> &Popover {
        &self.popover
    }

    pub fn popdown(&self) {
        self.popover.popdown();
    }

    pub fn set_on_select<F: Fn(&str) + 'static>(&self, callback: F) {
        *self.on_select.borrow_mut() = Some(Box::new(callback));
    }

    pub fn set_default_engine(&self, default_id: &str) {
        let normalized = default_id.to_lowercase();
        for (id, badge) in self.badges.borrow().iter() {
            badge.set_visible(id == &normalized);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::search_engines::SEARCH_ENGINES;

    #[test]
    fn test_search_engines_definition() {
        assert!(SEARCH_ENGINES.len() >= 5);
        let ids: Vec<&str> = SEARCH_ENGINES.iter().map(|e| e.id).collect();
        assert!(ids.contains(&"duckduckgo"));
        assert!(ids.contains(&"brave"));
        assert!(ids.contains(&"startpage"));
        assert!(ids.contains(&"ecosia"));
        assert!(ids.contains(&"qwant"));
        assert!(!ids.contains(&"google"));
        assert!(!ids.contains(&"yandex"));
        assert!(!ids.contains(&"bing"));

        for engine in picker_engines() {
            assert!(!engine.name.is_empty());
            assert!(!engine.monogram.is_empty());
            assert!(!engine.description_ru.is_empty());
            assert!(!engine.description_en.is_empty());
        }
    }
}
