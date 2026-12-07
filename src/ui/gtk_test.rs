use std::any::Any;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};

type GtkJob = Box<dyn FnOnce() + Send>;
type JobRequest = (GtkJob, mpsc::Sender<Result<(), Box<dyn Any + Send>>>);

static GTK_THREAD_TX: OnceLock<Option<mpsc::Sender<JobRequest>>> = OnceLock::new();

fn gtk_thread_sender() -> Option<&'static mpsc::Sender<JobRequest>> {
    GTK_THREAD_TX
        .get_or_init(|| {
            let (ready_tx, ready_rx) = mpsc::channel::<bool>();
            let (job_tx, job_rx) = mpsc::channel::<JobRequest>();

            let spawned = std::thread::Builder::new()
                .name("takeweb-gtk-test".to_string())
                .spawn(move || {
                    if libadwaita::init().is_err() {
                        let _ = ready_tx.send(false);
                        return;
                    }
                    let _ = ready_tx.send(true);
                    while let Ok((job, done_tx)) = job_rx.recv() {
                        let res = catch_unwind(AssertUnwindSafe(job));
                        let _ = done_tx.send(res);
                    }
                });

            match spawned {
                Ok(_) if ready_rx.recv().unwrap_or(false) => Some(job_tx),
                _ => None,
            }
        })
        .as_ref()
}

pub(crate) fn run_on_gtk_thread<F>(f: F)
where
    F: FnOnce() + Send + 'static,
{
    let Some(tx) = gtk_thread_sender() else {
        eprintln!("Skipping GTK test: no display available");
        return;
    };
    let (done_tx, done_rx) = mpsc::channel();
    tx.send((Box::new(f), done_tx))
        .expect("GTK test thread stopped unexpectedly");
    if let Err(payload) = done_rx.recv().expect("GTK test thread failed to respond") {
        resume_unwind(payload);
    }
}

pub(crate) fn pump_main_context(duration: Duration) {
    let ctx = glib::MainContext::default();
    let deadline = Instant::now() + duration;
    loop {
        while ctx.iteration(false) {}
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        std::thread::sleep((deadline - now).min(Duration::from_millis(5)));
    }
    while ctx.iteration(false) {}
}
