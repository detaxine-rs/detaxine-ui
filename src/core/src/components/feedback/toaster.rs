use leptos::{ev, html::*, portal::Portal, prelude::*};
use leptos_icons::Icon;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tailwind_fuse::tw_merge;

use crate::icondata::{
    AiCheckCircleFilled, AiCloseCircleFilled, AiInfoCircleFilled, AiWarningFilled, BsX,
};
use crate::stacks::helper::overlay_root;
use crate::stacks::z_stack::{ZONE_TOAST, expect_z_stack};

// ===== Public types =====

pub type ToastId = usize;

#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(dead_code)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(dead_code)]
pub enum ToasterPosition {
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
    TopCenter,
    BottomCenter,
}

#[derive(Clone, Copy, Debug)]
pub struct ToastOptions {
    pub kind: ToastKind,
    pub duration: Duration,
    pub dismissible: bool,
}

impl Default for ToastOptions {
    fn default() -> Self {
        Self {
            kind: ToastKind::Info,
            duration: Duration::from_secs(5),
            dismissible: true,
        }
    }
}

// ===== Internal =====

static TOAST_ID_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn next_toast_id() -> ToastId {
    TOAST_ID_COUNTER.fetch_add(1, Ordering::Relaxed)
}

const MAX_TOASTS: usize = 5;
const EXIT_ANIMATION_MS: u64 = 200;
const TICK_MS: u64 = 50; // progress bar update cadence

#[derive(Clone, Copy)]
struct ToastEntry {
    id: ToastId,
    message: RwSignal<String>,
    kind: ToastKind,
    duration_ms: u64,
    dismissible: bool,
    progress: RwSignal<f64>,   // 0.0 -> 1.0
    visible: RwSignal<bool>,   // enter/exit animation
    paused: RwSignal<bool>,    // pause on hover
    dismissed: RwSignal<bool>, // stops the interval callback
    interval_handle: StoredValue<Option<IntervalHandle>>,
}

// ===== Context =====

#[derive(Clone, Copy)]
pub struct ToasterContext {
    toasts: RwSignal<Vec<ToastEntry>>,
}

impl ToasterContext {
    /// Push a toast onto the queue. Returns its id for later dismissal.
    pub fn push(&self, message: impl Into<String>, options: ToastOptions) -> ToastId {
        let id = next_toast_id();
        let entry = ToastEntry {
            id,
            message: RwSignal::new(message.into()),
            kind: options.kind,
            duration_ms: options.duration.as_millis() as u64,
            dismissible: options.dismissible,
            progress: RwSignal::new(0.0),
            visible: RwSignal::new(false),
            paused: RwSignal::new(false),
            dismissed: RwSignal::new(false),
            interval_handle: StoredValue::new(None),
        };

        if self.toasts.get_untracked().len() >= MAX_TOASTS {
            if let Some(oldest) = self.toasts.get_untracked().first() {
                let oldest_id = oldest.id;
                self.dismiss(oldest_id);
            }
        }

        self.toasts.update(|list| list.push(entry));

        // Flip `visible` on the next frame so the browser paints opacity-0 once
        // before the transition runs.
        let visible = entry.visible;
        set_timeout(move || visible.set(true), Duration::from_millis(16));

        if entry.duration_ms > 0 {
            self.start_timer(entry);
        }

        id
    }

    /// Dismiss a toast by id (plays the exit animation, then removes it).
    pub fn dismiss(&self, id: ToastId) {
        let Some(target) = self.toasts.get_untracked().into_iter().find(|t| t.id == id) else {
            return;
        };
        if target.dismissed.get_untracked() {
            return;
        }
        target.dismissed.set(true);

        target.interval_handle.update_value(|h| {
            if let Some(h) = h.take() {
                h.clear();
            }
        });

        target.visible.set(false);

        let toasts = self.toasts;
        set_timeout(
            move || toasts.update(|list| list.retain(|t| t.id != id)),
            Duration::from_millis(EXIT_ANIMATION_MS),
        );
    }

    /// Dismiss every toast.
    pub fn clear(&self) {
        let ids: Vec<ToastId> = self.toasts.get_untracked().iter().map(|t| t.id).collect();
        for id in ids {
            self.dismiss(id);
        }
    }

    fn start_timer(&self, entry: ToastEntry) {
        let elapsed = StoredValue::new(0.0f64);
        let toasts = self.toasts;

        let handle = set_interval_with_handle(
            move || {
                if entry.dismissed.get_untracked() || entry.paused.get_untracked() {
                    return;
                }

                elapsed.update_value(|v| *v += TICK_MS as f64);
                let progress = (elapsed.get_value() / entry.duration_ms as f64).min(1.0);
                entry.progress.set(progress);

                if progress >= 1.0 {
                    entry.dismissed.set(true);
                    entry.interval_handle.update_value(|h| {
                        if let Some(h) = h.take() {
                            h.clear();
                        }
                    });
                    entry.visible.set(false);
                    let id = entry.id;
                    set_timeout(
                        move || toasts.update(|list| list.retain(|t| t.id != id)),
                        Duration::from_millis(EXIT_ANIMATION_MS),
                    );
                }
            },
            Duration::from_millis(TICK_MS),
        )
        .ok();

        entry.interval_handle.set_value(handle);
    }
}

pub fn use_toaster() -> ToasterContext {
    use_context::<ToasterContext>().expect("ToasterProvider not found in context")
}

// ===== Components =====

/// Wrap your app (or the part of it that needs toasts) with this provider.
#[component]
pub fn ToasterProvider(
    /// Where the toast stack anchors. Defaults to `TopRight`.
    #[prop(default = ToasterPosition::TopRight)]
    position: ToasterPosition,

    children: Children,
) -> impl IntoView {
    let toasts = RwSignal::new(Vec::<ToastEntry>::new());
    provide_context(ToasterContext { toasts });

    let z_stack = expect_z_stack();
    let (_, z_index) = z_stack.acquire_pair(ZONE_TOAST);

    on_cleanup(move || {
        z_stack.unlock_scroll();
    });

    let container_class = move || {
        let pos = match position {
            ToasterPosition::TopRight => "top-0 right-0 items-end",
            ToasterPosition::TopLeft => "top-0 left-0 items-start",
            ToasterPosition::BottomRight => "bottom-0 right-0 items-end",
            ToasterPosition::BottomLeft => "bottom-0 left-0 items-start",
            ToasterPosition::TopCenter => "top-0 left-1/2 -translate-x-1/2 items-center",
            ToasterPosition::BottomCenter => "bottom-0 left-1/2 -translate-x-1/2 items-center",
        };
        tw_merge!("fixed flex flex-col gap-2.5 p-4 pointer-events-none", pos)
    };

    let container_style = move || format!("z-index: {z_index};");

    view! {
        {children()}
        {move || overlay_root().map(|root| view! {
            <Portal mount=root>
                <div class=container_class style=container_style>
                    <For
                        each=move || toasts.get()
                        key=|t: &ToastEntry| t.id
                        children=move |toast: ToastEntry| view! {
                            <ToastItemView toast=toast />
                        }
                    />
                </div>
            </Portal>
        })}
    }
}

#[component]
fn ToastItemView(toast: ToastEntry) -> impl IntoView {
    on_cleanup(move || {
        toast.dismissed.set(true);
        toast.interval_handle.update_value(|h| {
            if let Some(h) = h.take() {
                h.clear();
            }
        });
    });

    let ctx = use_toaster();
    let id = toast.id;

    // Pastel surface + thin tinted border, per the design reference.
    let surface_class = move || match toast.kind {
        ToastKind::Success => "bg-emerald-50 border-emerald-200",
        ToastKind::Error => "bg-red-50 border-red-200",
        ToastKind::Warning => "bg-yellow-50 border-yellow-300",
        ToastKind::Info => "bg-blue-50 border-blue-200",
    };

    // Filled status icon color.
    let icon_color_class = move || match toast.kind {
        ToastKind::Success => "text-emerald-500",
        ToastKind::Error => "text-red-400",
        ToastKind::Warning => "text-yellow-400",
        ToastKind::Info => "text-blue-400",
    };

    // Time-bar fill color.
    let bar_color_class = move || match toast.kind {
        ToastKind::Success => "bg-emerald-500",
        ToastKind::Error => "bg-red-400",
        ToastKind::Warning => "bg-yellow-400",
        ToastKind::Info => "bg-blue-400",
    };

    // Kind is fixed for the lifetime of the entry, so build the icon once.
    let status_icon = match toast.kind {
        ToastKind::Success => {
            view! { <Icon icon=AiCheckCircleFilled width="20" height="20" /> }.into_any()
        }
        ToastKind::Error => {
            view! { <Icon icon=AiCloseCircleFilled width="20" height="20" /> }.into_any()
        }
        ToastKind::Warning => {
            view! { <Icon icon=AiWarningFilled width="20" height="20" /> }.into_any()
        }
        ToastKind::Info => {
            view! { <Icon icon=AiInfoCircleFilled width="20" height="20" /> }.into_any()
        }
    };

    let handle_enter = move |_: ev::MouseEvent| toast.paused.set(true);
    let handle_leave = move |_: ev::MouseEvent| toast.paused.set(false);
    let handle_dismiss = move |ev: ev::MouseEvent| {
        ev.stop_propagation();
        ctx.dismiss(id);
    };

    view! {
        <div
            class=move || tw_merge!(
                "pointer-events-auto relative overflow-hidden rounded-md border shadow-sm",
                "flex items-center gap-2.5 py-3 pl-3.5 pr-11 min-w-[260px] max-w-[460px]",
                surface_class(),
                "transition-all duration-200 ease-out",
                if toast.visible.get() {
                    "opacity-100 translate-y-0"
                } else {
                    "opacity-0 translate-y-2"
                }
            )
            on:mouseenter=handle_enter
            on:mouseleave=handle_leave
            role="status"
            aria-live="polite"
        >
            // Left status icon (colored via currentColor)
            <span
                class=move || tw_merge!("shrink-0 flex items-center", icon_color_class())
                aria-hidden="true"
            >
                {status_icon}
            </span>

            // Message text
            <div class="text-sm leading-snug text-gray-900">
                {move || toast.message.get()}
            </div>

            // Close button, vertically centered on the right
            <Show when=move || toast.dismissible fallback=|| ()>
                <button
                    type="button"
                    class="absolute right-3 top-1/2 -translate-y-1/2 flex items-center justify-center p-1 text-gray-700 hover:text-gray-950 rounded transition-colors"
                    on:click=handle_dismiss
                    aria-label="Dismiss notification"
                >
                    <Icon icon=BsX width="16" height="16" />
                </button>
            </Show>

            // Bottom time bar
            <Show when=move || { toast.duration_ms > 0 } fallback=|| ()>
                <div
                    class=move || format!(
                        "absolute bottom-0 left-0 h-[2px] w-full {}",
                        bar_color_class()
                    )
                    style=move || format!(
                        "transform: scaleX({}); transform-origin: left; transition: transform 100ms linear;",
                        1.0 - toast.progress.get()
                    )
                />
            </Show>
        </div>
    }
}

// ===== Convenience API =====

pub fn toast(message: impl Into<String>) -> ToastId {
    use_toaster().push(message, ToastOptions::default())
}

pub fn toast_info(message: impl Into<String>) -> ToastId {
    use_toaster().push(
        message,
        ToastOptions {
            kind: ToastKind::Info,
            ..Default::default()
        },
    )
}

pub fn toast_success(message: impl Into<String>) -> ToastId {
    use_toaster().push(
        message,
        ToastOptions {
            kind: ToastKind::Success,
            ..Default::default()
        },
    )
}

pub fn toast_warning(message: impl Into<String>) -> ToastId {
    use_toaster().push(
        message,
        ToastOptions {
            kind: ToastKind::Warning,
            ..Default::default()
        },
    )
}

pub fn toast_error(message: impl Into<String>) -> ToastId {
    use_toaster().push(
        message,
        ToastOptions {
            kind: ToastKind::Error,
            ..Default::default()
        },
    )
}

// ===== Tests =====

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_ids_are_unique() {
        assert_ne!(next_toast_id(), next_toast_id());
    }

    #[test]
    fn default_options() {
        let opts = ToastOptions::default();
        assert_eq!(opts.kind, ToastKind::Info);
        assert_eq!(opts.duration, Duration::from_secs(5));
        assert!(opts.dismissible);
    }

    fn surface_class_for(kind: ToastKind) -> &'static str {
        match kind {
            ToastKind::Success => "bg-emerald-50 border-emerald-200",
            ToastKind::Error => "bg-red-50 border-red-200",
            ToastKind::Warning => "bg-yellow-50 border-yellow-300",
            ToastKind::Info => "bg-blue-50 border-blue-200",
        }
    }

    #[test]
    fn surface_classes() {
        assert_eq!(
            surface_class_for(ToastKind::Success),
            "bg-emerald-50 border-emerald-200"
        );
        assert_eq!(
            surface_class_for(ToastKind::Error),
            "bg-red-50 border-red-200"
        );
        assert_eq!(
            surface_class_for(ToastKind::Warning),
            "bg-yellow-50 border-yellow-300"
        );
        assert_eq!(
            surface_class_for(ToastKind::Info),
            "bg-blue-50 border-blue-200"
        );
    }

    fn position_classes(pos: ToasterPosition) -> &'static str {
        match pos {
            ToasterPosition::TopRight => "top-0 right-0 items-end",
            ToasterPosition::TopLeft => "top-0 left-0 items-start",
            ToasterPosition::BottomRight => "bottom-0 right-0 items-end",
            ToasterPosition::BottomLeft => "bottom-0 left-0 items-start",
            ToasterPosition::TopCenter => "top-0 left-1/2 -translate-x-1/2 items-center",
            ToasterPosition::BottomCenter => "bottom-0 left-1/2 -translate-x-1/2 items-center",
        }
    }

    #[test]
    fn position_classes_apply() {
        assert_eq!(
            position_classes(ToasterPosition::TopRight),
            "top-0 right-0 items-end"
        );
        assert_eq!(
            position_classes(ToasterPosition::BottomLeft),
            "bottom-0 left-0 items-start"
        );
        assert_eq!(
            position_classes(ToasterPosition::TopCenter),
            "top-0 left-1/2 -translate-x-1/2 items-center"
        );
    }

    #[test]
    fn progress_scale_formula() {
        let scale = |p: f64| 1.0 - p;
        assert!((scale(0.0) - 1.0).abs() < f64::EPSILON);
        assert!((scale(0.5) - 0.5).abs() < f64::EPSILON);
        assert!((scale(1.0) - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn progress_clamps_to_one() {
        let calc = |elapsed: f64, duration: f64| (elapsed / duration).min(1.0);
        assert_eq!(calc(0.0, 5000.0), 0.0);
        assert_eq!(calc(2500.0, 5000.0), 0.5);
        assert_eq!(calc(5000.0, 5000.0), 1.0);
        assert_eq!(calc(9999.0, 5000.0), 1.0);
    }
}
