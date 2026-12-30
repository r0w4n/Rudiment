//! Shared modal shell (issue 811): one component enforces the fixed header
//! (title left, actions and close right), the single scrollable body and the
//! optional fixed footer so every app modal keeps identical geometry.

use leptos::prelude::*;
use lucide_leptos::X;

#[component]
pub(super) fn ModalShell(
    id: &'static str,
    shell_class: Signal<String>,
    labelled_by: &'static str,
    eyebrow: &'static str,
    title: &'static str,
    #[prop(optional)] subtitle: Option<AnyView>,
    #[prop(optional)] secondary_action: Option<AnyView>,
    #[prop(optional)] primary_action: Option<AnyView>,
    close_id: &'static str,
    close_label: &'static str,
    close_signal: RwSignal<bool>,
    pending_import_delete: Option<RwSignal<Option<(String, String)>>>,
    restore_focus: fn(),
    swallow_shortcuts: bool,
    inert: Signal<bool>,
    body_id: &'static str,
    show_footer: Signal<bool>,
    #[prop(optional)] footer: Option<AnyView>,
    children: Children,
) -> impl IntoView {
    let close_button = move || {
        if let Some(pending) = pending_import_delete {
            pending.set(None);
        }
        close_signal.set(false);
        restore_focus();
    };
    let on_keydown = move |event: web_sys::KeyboardEvent| match event.key().as_str() {
        "Escape" => {
            event.prevent_default();
            event.stop_propagation();
            close_button();
        }
        "Tab" => crate::trap_dialog_tab(&event, &format!("#{id}")),
        "j" | "J" | "r" | "R"
            if swallow_shortcuts && !crate::keyboard_targets_form_field(&event) =>
        {
            event.prevent_default();
            event.stop_propagation();
        }
        " " if swallow_shortcuts
            && !crate::keyboard_targets_control(&event)
            && !crate::keyboard_targets_form_field(&event) =>
        {
            event.prevent_default();
            event.stop_propagation();
        }
        _ => {}
    };
    view! {
      <section id=id class=move || format!("modal-shell {}", shell_class.get()) role="dialog" aria-modal="true" aria-labelledby=labelled_by inert=move || inert.get()
        on:click=|event| event.stop_propagation()
        on:keydown=on_keydown>
        <header class="modal-shell-header">
          <div class="modal-shell-heading">
            <span class="eyebrow">{eyebrow}</span>
            <h2 id=labelled_by>{title}</h2>
            {subtitle}
          </div>
          <div class="modal-shell-actions">
            {secondary_action}
            {primary_action}
            <button id=close_id class="modal-shell-close" aria-label=close_label on:click=move |_| close_button()><X size=20/></button>
          </div>
        </header>
        <div id=body_id class="modal-shell-body">{children()}</div>
        <footer class=move || if show_footer.get() { "modal-shell-footer" } else { "modal-shell-footer hidden" }>{footer}</footer>
      </section>
    }
}
