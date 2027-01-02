//! The Fleet only reads bounded, immutable snapshots. Explorer can block or
//! restart independently of the window sampler. Neither worker owns the Fleet.
use super::occlusion::{RawSurface, ScreenRect, SurfaceId, SurfaceKind, SurfaceSnapshot};
use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, Result, BOOL},
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, RECT, RPC_E_CHANGED_MODE, WAIT_FAILED},
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
            Gdi::ClientToScreen,
        },
        System::{
            Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IServiceProvider, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED},
            SystemServices::{SFGAO_FOLDER, SFGAO_LINK},
            Threading::{CreateEventW, SetEvent, INFINITE},
            Variant::VARIANT,
        },
        UI::{
            HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
            Shell::{
                Common::ITEMIDLIST, IFolderView, IFolderView2, ILGetSize, IShellBrowser, IShellFolder, IShellWindows, SID_STopLevelBrowser, ShellWindows,
                SVGIO_ALLVIEW, SWC_DESKTOP, SWFO_NEEDDISPATCH,
            },
            WindowsAndMessaging::{
                DispatchMessageW, EnumWindows, GetClassNameW, GetTopWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
                IsWindowVisible, MsgWaitForMultipleObjectsEx, PeekMessageW, TranslateMessage, GWL_EXSTYLE, GW_HWNDNEXT, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE,
                QS_ALLINPUT, WM_QUIT, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            },
        },
    },
};

const PERIOD: Duration = Duration::from_millis(250);
const LIMIT: usize = 2048;

#[derive(Default)]
pub(super) struct Cache {
    windows: Option<WindowWorker>,
    desktop: OnceLock<Option<DesktopWorker>>,
}

struct WindowWorker {
    excluded: Arc<Mutex<Vec<usize>>>,
    wake: SyncSender<()>,
    latest: Arc<Mutex<Option<Sample<SurfaceSnapshot>>>>,
}

#[derive(Default)]
struct IconCache {
    generation: u64,
    sample: Option<Sample<Vec<RawSurface>>>,
}

struct DesktopWorker {
    active: Arc<AtomicBool>,
    refresh_requested: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    wake: Arc<OwnedHandle>,
    latest: Arc<Mutex<IconCache>>,
}

struct Sample<T> {
    started: Instant,
    value: Arc<T>,
}

impl<T> Sample<T> {
    // Time from start, not completion: a stalled query cannot revive a stale perch.
    fn fresh(&self, now: Instant) -> Option<Arc<T>> {
        (now.saturating_duration_since(self.started) <= PERIOD * 3).then(|| self.value.clone())
    }
}

impl DesktopWorker {
    fn start(mut collect: impl FnMut(&Apartment) -> Result<Vec<RawSurface>> + Send + 'static) -> Option<Self> {
        // SAFETY: unnamed auto-reset event. OwnedHandle takes sole ownership
        // and calls CloseHandle after both the waiter and sender release it.
        let event = unsafe { CreateEventW(None, false, false, None) }.ok()?;
        let worker = Self {
            wake: Arc::new(unsafe { OwnedHandle::from_raw_handle(event.0) }),
            active: Arc::new(AtomicBool::new(false)),
            refresh_requested: Arc::new(AtomicBool::new(false)),
            alive: Arc::new(AtomicBool::new(true)),
            latest: Default::default(),
        };
        let wake = worker.wake.clone();
        let active = worker.active.clone();
        let refresh = worker.refresh_requested.clone();
        let alive = worker.alive.clone();
        let latest = worker.latest.clone();
        std::thread::Builder::new()
            .name("shimeji-desktop".into())
            .spawn(move || {
                unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
                let apartment = Apartment::init();
                let mut next = Instant::now();
                let mut msg = MSG::default();
                while alive.load(Ordering::Acquire) {
                    // SAFETY: dispatch this STA's messages without holding any locks.
                    unsafe {
                        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                            if msg.message == WM_QUIT {
                                return;
                            }
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                    let timeout = if active.load(Ordering::Acquire) {
                        let started = Instant::now();
                        if refresh.swap(false, Ordering::AcqRel) || started >= next {
                            // Only deactivation invalidates an in-flight sample. Repeated
                            // refresh requests must not starve the window sampler.
                            let generation = latest.lock().unwrap_or_else(|e| e.into_inner()).generation;
                            let items = apartment.as_ref().and_then(|sta| collect(sta).ok());
                            let mut cache = latest.lock().unwrap_or_else(|e| e.into_inner());
                            if active.load(Ordering::Acquire) && generation == cache.generation {
                                cache.sample = items.map(|v| Sample { started, value: Arc::new(v) });
                            }
                            next = Instant::now() + PERIOD;
                            continue;
                        }
                        (next - started).as_millis().max(1) as u32
                    } else {
                        INFINITE
                    };
                    // SAFETY: the thread owns a reference to the event for the entire wait.
                    let handles = [HANDLE(wake.as_raw_handle())];
                    if unsafe { MsgWaitForMultipleObjectsEx(Some(&handles), timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE) } == WAIT_FAILED {
                        break;
                    }
                }
            })
            .ok()?;
        Some(worker)
    }

    fn signal(&self) {
        // SAFETY: the shared event stays open through SetEvent.
        let _ = unsafe { SetEvent(HANDLE(self.wake.as_raw_handle())) };
    }

    fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Release);
        if active {
            self.request_refresh();
        } else {
            let mut cache = self.latest.lock().unwrap_or_else(|e| e.into_inner());
            cache.generation = cache.generation.wrapping_add(1);
            cache.sample = None;
            self.signal();
        }
    }

    fn request_refresh(&self) {
        self.refresh_requested.store(true, Ordering::Release);
        self.signal();
    }
}

impl Drop for DesktopWorker {
    fn drop(&mut self) {
        // Never join under the Fleet lock. The STA drops its own apartment on exit.
        self.alive.store(false, Ordering::Release);
        self.signal();
    }
}

fn window_worker(mut sample: impl FnMut() + Send + 'static) -> SyncSender<()> {
    let (tx, rx) = mpsc::sync_channel(1);
    let _ = std::thread::Builder::new().name("shimeji-windows".into()).spawn(move || {
        // This dedicated thread uses physical screen pixels for its entire lifetime.
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        loop {
            sample();
            match rx.recv_timeout(PERIOD) {
                Err(RecvTimeoutError::Disconnected) => break,
                Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            }
        }
    });
    tx
}

impl Cache {
    pub fn sync(&mut self, handles: Vec<usize>) {
        if handles.is_empty() {
            self.windows = None;
            if let Some(Some(desktop)) = self.desktop.get() {
                desktop.set_active(false);
            }
        } else if let Some(windows) = &self.windows {
            *windows.excluded.lock().unwrap_or_else(|e| e.into_inner()) = handles;
            self.refresh();
        } else {
            let desktop = self.desktop.get_or_init(|| DesktopWorker::start(Apartment::icons));
            let icons = desktop.as_ref().map(|worker| {
                worker.set_active(true);
                worker.latest.clone()
            });
            self.windows = Some(WindowWorker::start(handles, icons));
        }
    }

    pub fn refresh(&self) {
        if let Some(w) = &self.windows {
            if let Some(Some(desktop)) = self.desktop.get() {
                desktop.request_refresh();
            }
            let _ = w.wake.try_send(());
        }
    }

    pub fn snapshot(&self, now: Instant) -> Arc<SurfaceSnapshot> {
        self.windows
            .as_ref()
            .and_then(|w| w.latest.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.fresh(now))
            .unwrap_or_default()
    }
}

fn combine(windows: Vec<RawSurface>, icons: Option<Arc<Vec<RawSurface>>>) -> SurfaceSnapshot {
    SurfaceSnapshot::collect(windows.into_iter().chain(icons.iter().flat_map(|v| v.iter().copied())))
}

impl WindowWorker {
    fn start(handles: Vec<usize>, desktop: Option<Arc<Mutex<IconCache>>>) -> Self {
        let excluded = Arc::new(Mutex::new(handles));
        let skip = excluded.clone();
        let latest = Arc::new(Mutex::new(None));
        let output = latest.clone();
        let wake = window_worker(move || {
            let started = Instant::now();
            let handles = skip.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let items = z_order()
                .into_iter()
                .filter(|h| !handles.contains(&(h.0 as usize)))
                .filter_map(window)
                .collect();
            let icons = desktop
                .as_ref()
                .and_then(|cache| cache.lock().unwrap_or_else(|e| e.into_inner()).sample.as_ref()?.fresh(Instant::now()));
            let value = Arc::new(combine(items, icons));
            *output.lock().unwrap_or_else(|e| e.into_inner()) = Some(Sample { started, value });
        });
        Self { excluded, wake, latest }
    }
}

fn z_order() -> Vec<HWND> {
    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> BOOL {
        // SAFETY: EnumWindows invokes this synchronously with the pointer below.
        let out = unsafe { &mut *(param.0 as *mut Vec<HWND>) };
        out.push(hwnd);
        (out.len() < LIMIT).into()
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    // SAFETY: opaque top-level HWNDs may go stale; none are dereferenced.
    unsafe {
        if let Ok(mut h) = GetTopWindow(None) {
            while out.len() < LIMIT && seen.insert(h.0 as usize) {
                out.push(h);
                match GetWindow(h, GW_HWNDNEXT) {
                    Ok(next) => h = next,
                    Err(_) if IsWindowVisible(h).as_bool() || windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(h)).as_bool() => return out,
                    Err(_) => break,
                }
            }
        }
        out.clear();
        let _ = EnumWindows(Some(visit), LPARAM(std::ptr::from_mut(&mut out) as isize));
    }
    out
}

fn window(h: HWND) -> Option<RawSurface> {
    // SAFETY: synchronous queries only, with correctly sized local output buffers.
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return None;
        }
        let mut class = [0u16; 128];
        let n = GetClassNameW(h, &mut class) as usize;
        let name = String::from_utf16_lossy(&class[..n]);
        if matches!(name.as_str(), "Progman" | "WorkerW") {
            return None;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(h, DWMWA_CLOAKED, std::ptr::from_mut(&mut cloaked).cast(), size_of::<u32>() as u32).is_ok() && cloaked != 0 {
            return None;
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, std::ptr::from_mut(&mut r).cast(), size_of::<RECT>() as u32).is_err() {
            GetWindowRect(h, &mut r).ok()?;
        }
        let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let app = style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0
            && !matches!(name.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "#32768" | "tooltips_class32");
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        Some(RawSurface {
            id: SurfaceId(((pid as u64) << 32) | (h.0 as u32 as u64)),
            kind: app.then_some(SurfaceKind::Window),
            rect: ScreenRect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            },
        })
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: paired with successful CoInitializeEx on this same thread.
        unsafe { CoUninitialize() };
    }
}
struct Pidl(*mut ITEMIDLIST);
impl Drop for Pidl {
    fn drop(&mut self) {
        // SAFETY: Item transfers one task-allocator-owned PIDL to this guard.
        unsafe { CoTaskMemFree(Some(self.0.cast())) };
    }
}

impl Apartment {
    fn init() -> Option<Self> {
        let status = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if status == RPC_E_CHANGED_MODE || status.is_err() {
            return None;
        }
        Some(Self)
    }

    fn icons(&self) -> Result<Vec<RawSurface>> {
        // SAFETY: all interfaces, out parameters and PIDLs stay on the STA.
        // No paths or display names are requested. Only opaque identity and
        // physical geometry leave the apartment.
        unsafe {
            let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
            let dispatch = shell.FindWindowSW(&VARIANT::from(0i32), &VARIANT::default(), SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH)?;
            let browser: IShellBrowser = dispatch.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
            let view = browser.QueryActiveShellView()?;
            let hwnd = view.GetWindow()?;
            let fv: IFolderView = view.cast()?;
            let folder: IShellFolder = fv.GetFolder()?;
            let mut size = 0;
            fv.cast::<IFolderView2>()?.GetViewModeAndIconSize(&mut Default::default(), &mut size)?;
            let mut icons = Vec::new();
            if size <= 0 || !IsWindowVisible(hwnd).as_bool() {
                return Ok(icons);
            }
            let mask = SFGAO_FOLDER.0 | SFGAO_LINK.0;
            for index in 0..fv.ItemCount(SVGIO_ALLVIEW)?.min(LIMIT as i32) {
                let Ok(raw) = fv.Item(index) else { continue };
                let pidl = Pidl(raw);
                let mut flags = mask;
                if raw.is_null() || folder.GetAttributesOf(&[pidl.0], &mut flags).is_err() || flags & mask == 0 {
                    continue;
                }
                let Ok(mut pt) = fv.GetItemPosition(pidl.0) else { continue };
                // Explorer reports client pixels, not logical DIPs. In PMv2
                // ClientToScreen already accounts for the virtual desktop origin.
                if !ClientToScreen(hwnd, &mut pt).as_bool() {
                    continue;
                }
                let mut hash = DefaultHasher::new();
                std::slice::from_raw_parts(raw.cast::<u8>(), ILGetSize(Some(raw)) as usize).hash(&mut hash);
                icons.push(RawSurface {
                    id: SurfaceId(hash.finish()),
                    kind: Some(SurfaceKind::DesktopIcon),
                    rect: ScreenRect {
                        left: pt.x,
                        top: pt.y,
                        right: pt.x.saturating_add(size),
                        bottom: pt.y.saturating_add(size),
                    },
                });
            }
            Ok(icons)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_requests_coalesce_and_idle_disconnects_window_sampler() {
        let (wake, w) = mpsc::sync_channel(1);
        let mut cache = Cache {
            windows: Some(WindowWorker {
                wake,
                excluded: Default::default(),
                latest: Default::default(),
            }),
            desktop: Default::default(),
        };
        for _ in 0..16 {
            cache.refresh();
        }
        assert_eq!(w.try_iter().count(), 1);
        cache.sync(Vec::new());
        assert_eq!(w.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        assert!(cache.desktop.get().is_none());
    }

    #[test]
    fn stalled_sta_is_reused_across_toggles_and_pumps_messages_while_idle() {
        use windows::Win32::{Foundation::WPARAM, System::Threading::GetCurrentThreadId, UI::WindowsAndMessaging::PostThreadMessageW};
        let (calls, received) = mpsc::channel();
        let (resume, blocked) = mpsc::channel();
        let timeout = Duration::from_secs(5);
        let worker = DesktopWorker::start(move |_| {
            let _ = calls.send(unsafe { GetCurrentThreadId() });
            let _ = blocked.recv_timeout(timeout);
            Ok(Vec::new())
        })
        .unwrap();
        let mut cache = Cache {
            desktop: OnceLock::from(Some(worker)),
            windows: None,
        };
        cache.sync(vec![1]);
        let id = received.recv_timeout(timeout).unwrap();
        // Keep the first Explorer call blocked throughout the off/on burst.
        for _ in 0..8 {
            cache.sync(Vec::new());
            cache.sync(vec![1]);
            cache.refresh();
        }
        resume.send(()).unwrap();
        assert_eq!(received.recv_timeout(timeout).unwrap(), id);
        let worker = cache.desktop.get().unwrap().as_ref().unwrap();
        assert!(worker.latest.lock().unwrap().sample.is_none());
        for _ in 0..16 {
            cache.refresh();
        }
        resume.send(()).unwrap();
        assert_eq!(received.recv_timeout(timeout).unwrap(), id);
        assert!(worker.latest.lock().unwrap().sample.is_some());
        cache.sync(Vec::new());
        resume.send(()).unwrap();
        assert_eq!(received.recv_timeout(PERIOD * 2), Err(RecvTimeoutError::Timeout));
        // A posted message alone must wake the inactive apartment.
        unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM::default(), LPARAM::default()) }.unwrap();
        assert_eq!(received.recv_timeout(timeout), Err(RecvTimeoutError::Disconnected));
    }
    #[test]
    fn stale_collection_cannot_resurrect_old_geometry() {
        let started = Instant::now();
        let sample = Sample {
            started,
            value: Arc::new(SurfaceSnapshot::default()),
        };
        assert!(sample.fresh(started + PERIOD).is_some());
        assert!(sample.fresh(started + Duration::from_secs(1)).is_none());
    }
    #[test]
    fn explorer_failure_keeps_window_edges() {
        let (calls, received) = mpsc::channel();
        let worker = DesktopWorker::start(move |_| {
            let _ = calls.send(());
            Err(windows::Win32::Foundation::E_FAIL.into())
        })
        .unwrap();
        worker.latest.lock().unwrap().sample = Some(Sample {
            started: Instant::now(),
            value: Arc::new(Vec::new()),
        });
        worker.set_active(true);
        // The second attempt proves the first failure has been published and retried.
        for _ in 0..2 {
            received.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        let icons = worker.latest.lock().unwrap().sample.as_ref().map(|s| s.value.clone());
        assert!(icons.is_none());
        let rect = ScreenRect {
            left: 10,
            right: 400,
            top: 300,
            bottom: 600,
        };
        let sample = combine(
            vec![RawSurface {
                rect,
                id: SurfaceId(1),
                kind: Some(SurfaceKind::Window),
            }],
            icons,
        );
        let area = super::super::placement::Area {
            key: String::new(),
            left: 0,
            top: 0,
            width: 800,
            height: 600,
            dpi: 1.,
        };
        assert_eq!(sample.segments(&area, 160).next().unwrap().y, 300);
    }
}
