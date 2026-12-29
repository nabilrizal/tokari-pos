//! Replacing the installed program. A copy of the old one does this while the
//! program itself is closed, so that something is left when the new one fails.

use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use slint::{CloseRequestResponse, ComponentHandle};
use tokari_update::{Hands, Job, Sources, Task, Workshop};

use crate::app::{Place, VERSION};
use crate::platform::single_instance;
use crate::recovery;
use crate::ui::MainWindow;

/// Held by the program for as long as it is open.
pub const PROGRAM: &str = "TokariPOS";
/// Held while the program is being replaced.
const REPLACING: &str = "TokariPOS-pembaruan";
/// Asks a copy of the program to do the job in the file that follows.
pub const REPLACE: &str = "--pasang";
/// Told to a version that is opened to see whether it works.
pub const TRIED: &str = "--setelah-pembaruan";
/// How long the program may take to close.
const TO_CLOSE: Duration = Duration::from_secs(120);
/// How long a new version may take to open, with old data to convert.
const TO_OPEN: Duration = Duration::from_secs(300);
const AGAIN: Duration = Duration::from_millis(200);

/// Where this copy is replaced from. `None` unless an installer put it there,
/// as another installer would then not replace it.
pub fn place(data: &Path) -> Option<Place> {
    let app = std::env::current_exe().ok()?;
    let trusted = tokari_update::trusted_key().ok()?;
    let installed = app.parent()?.join("unins000.exe").is_file();
    installed.then(|| Place {
        workshop: Workshop(data.join("pembaruan")),
        app,
        database: data.join("tokari.db"),
        trusted,
    })
}

/// Where versions are published, or `TOKARI_UPDATE_HOME` when set. Whatever is
/// there still has to be signed.
pub fn sources() -> Sources {
    match std::env::var("TOKARI_UPDATE_HOME") {
        Ok(home) if !home.is_empty() => Sources {
            news: home.clone(),
            installers: home,
        },
        _ => Sources::default(),
    }
}

/// Whether the program is being replaced at this moment.
pub fn in_progress() -> bool {
    single_instance(REPLACING).is_none()
}

/// Starts the copy that does the job.
pub fn start(helper: &Path, job: &Path) -> std::io::Result<()> {
    Command::new(helper).arg(REPLACE).arg(job).spawn()?;
    Ok(())
}

/// Offers the version before this one on the error screen. Only when that one
/// can read the data as it is: here nobody can tell what would be lost.
pub fn offer_previous(ui: &MainWindow, place: Place) {
    let way = place.workshop.way_back(VERSION);
    let Some(way) = way.filter(|w| !w.schema_changed) else {
        return;
    };
    ui.set_previous_version(way.from.as_str().into());
    let weak = ui.as_weak();
    ui.on_go_to_previous(move || {
        let job = Job {
            task: Task::GoBack { data: false },
            way: way.clone(),
            app: place.app.clone(),
            database: place.database.clone(),
        };
        let started = place
            .workshop
            .prepare(&place.app, &job)
            .map_err(|e| e.to_string())
            .and_then(|(helper, job)| start(&helper, &job).map_err(|e| e.to_string()));
        match (started, weak.upgrade()) {
            // Fails only if the loop has ended, and that is what is wanted.
            (Ok(()), _) => drop(slint::quit_event_loop()),
            (Err(why), Some(ui)) => {
                ui.set_failure(format!("Versi lama tidak bisa dikembalikan: {why}").into());
            }
            _ => {}
        }
    });
}

/// The whole life of the copy that replaces the program.
pub fn run(job_file: &Path) -> Result<(), slint::PlatformError> {
    let (Some(job), Some(folder)) = (Workshop::read_job(job_file), job_file.parent()) else {
        return Ok(());
    };
    let Some(guard) = single_instance(REPLACING) else {
        return Ok(());
    };
    let workshop = Workshop(folder.to_path_buf());
    let ui = MainWindow::new()?;
    let doing = match &job.task {
        Task::Update { .. } => format!("Memasang Tokari {}.", job.way.to),
        Task::GoBack { .. } => format!("Mengembalikan Tokari {}.", job.way.from),
    };
    let text = format!("{doing}\n\nTokari terbuka lagi sendiri. Jangan matikan komputer.");
    ui.set_failure(text.into());
    ui.set_working(true);
    ui.set_screen("fatal".into());
    ui.window()
        .on_close_requested(|| CloseRequestResponse::KeepWindowShown);

    let app = job.app.clone();
    let busy = thread::spawn(move || {
        let open = carry_out(&workshop, &job);
        let _ = slint::quit_event_loop();
        open
    });
    // Without a window the work still has to be finished.
    let shown = ui.run();
    let open = busy.join().unwrap_or(false);
    drop(guard);
    if !open {
        // There is nobody left to tell if even this fails.
        let _ = Command::new(app).spawn();
    }
    shown
}

/// Returns whether the program is open again.
fn carry_out(workshop: &Workshop, job: &Job) -> bool {
    let Ok(trusted) = tokari_update::trusted_key() else {
        return false;
    };
    let hands = Hands {
        closed: &closed,
        install: &|installer| install(installer, &job.app),
        try_new: &|| try_new(workshop, &job.app),
        restore: &|database, backup| {
            let aside = database.with_file_name("backup");
            recovery::restore(database, backup, &aside)
        },
    };
    let outcome = workshop.carry_out(job, &trusted, &hands);
    outcome.failure.is_empty() && matches!(job.task, Task::Update { .. })
}

fn closed() -> bool {
    let asked = Instant::now();
    while single_instance(PROGRAM).is_none() {
        if asked.elapsed() > TO_CLOSE {
            return false;
        }
        thread::sleep(AGAIN);
    }
    true
}

fn install(installer: &Path, app: &Path) -> Result<(), String> {
    let folder = app.parent().unwrap_or(app);
    let status = Command::new(installer)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"])
        .arg(format!("/DIR={}", folder.display()))
        .status()
        .map_err(|e| format!("installer tidak bisa dijalankan ({e})"))?;
    match status.success() {
        true => Ok(()),
        false => Err(format!("installer gagal ({status})")),
    }
}

fn try_new(workshop: &Workshop, app: &Path) -> Result<(), String> {
    let mut child = Command::new(app)
        .arg(TRIED)
        .spawn()
        .map_err(|e| format!("versi baru tidak bisa dijalankan ({e})"))?;
    let asked = Instant::now();
    let why = loop {
        // Looked at before the word, which may come just before the end.
        let ended = matches!(child.try_wait(), Ok(Some(_)));
        match workshop.reported() {
            Some(Ok(())) => return Ok(()),
            Some(Err(why)) => break why,
            None if ended => break "versi baru langsung tertutup".into(),
            None if asked.elapsed() > TO_OPEN => break "versi baru tidak kunjung terbuka".into(),
            None => thread::sleep(AGAIN),
        }
    };
    // It must let go of the program and the data before they are put back.
    let _ = child.kill();
    let _ = child.wait();
    Err(why)
}

/// Says that this version, opened to be tried, is of no use.
pub fn report_failure(data: &Path, why: &str) {
    Workshop(data.join("pembaruan")).report(Err(why));
}

/// Says that it works, once its window has been answering for a moment.
pub fn report_success(data: &Path) {
    let workshop = Workshop(data.join("pembaruan"));
    slint::Timer::single_shot(Duration::from_millis(1500), move || {
        workshop.report(Ok(()));
    });
}
