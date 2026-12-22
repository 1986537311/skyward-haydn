//! The apps page: the packages installed on the data partition, the room
//! their code and data take, and clearing a package's data or uninstalling a
//! user app, both behind a swipe.

use super::*;

/// What the page of one app can do to it, once its swipe is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppAsk {
    /// Delete what the app keeps in its data directories, keeping the app and
    /// its code.
    Clear,
    /// Remove a user app: its code directories and all of its data.
    Uninstall,
}

/// Clearing an app's data or uninstalling it under way, or how it last
/// ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppJob {
    /// The package the work is on.
    pub package: String,
    pub action: AppAsk,
    /// None while it is under way, then how it went.
    pub outcome: Option<AppEnd>,
}

impl AppJob {
    /// Whether it is still going.
    pub fn running(&self) -> bool {
        self.outcome.is_none()
    }
}

/// How clearing an app's data or uninstalling it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppEnd {
    Cleared { freed: u64 },
    Uninstalled { freed: u64 },
    Failed(String),
}

impl App {
    /// The apps were read: the packages and their sizes, or why they could
    /// not be read.
    pub fn set_apps(&mut self, apps: Result<Vec<InstalledApp>, String>) {
        self.state.apps = Some(apps);
        self.state.apps_reading = false;
        self.refresh();
    }

    /// The runtime has started reading the apps.
    pub fn apps_read_started(&mut self) {
        self.state.apps_reading = true;
        self.refresh();
    }

    /// The apps page is opening: the list is read again for what changed
    /// since it last was.
    pub(super) fn apps_arriving(&mut self) -> Vec<Effect> {
        self.state.apps_reading = true;
        self.refresh();
        vec![Effect::ReadApps]
    }

    /// What was to be done to an app did not start: why. The app's page says
    /// so, and the swipe can be made again.
    pub fn app_failed(&mut self, why: &str, now: u64) {
        if let Some(job) = self.state.app_job.as_mut() {
            job.outcome = Some(AppEnd::Failed(why.to_string()));
        }
        self.state.app_ask = None;
        self.refresh();
        self.say(why, now);
    }

    /// Clearing the app's data or uninstalling it ended, as `end` says. An
    /// uninstalled app leaves the list and its page at once, and the list is
    /// read again for the sizes a clear changed; a failure stays on the app's
    /// page and says why.
    pub fn app_job_ended(&mut self, end: AppEnd, now: u64) {
        let l = self.state.lang;
        let Some(job) = self.state.app_job.as_mut() else { return };
        let package = job.package.clone();
        let uninstalled = matches!(end, AppEnd::Uninstalled { .. });
        let failed = match &end {
            AppEnd::Failed(why) => Some(why.clone()),
            _ => None,
        };
        job.outcome = Some(end);
        self.state.app_ask = None;
        if let Some(why) = failed {
            self.refresh();
            self.say(&why, now);
            return;
        }
        if uninstalled {
            // The list no longer holds it, and its page gives way to the
            // list, which is read again for the rest.
            if let Some(Ok(apps)) = &mut self.state.apps {
                apps.retain(|app| app.package != package);
            }
            self.leave(true);
            while self.screen() == Screen::AppInfo && self.stack.len() > self.min_stack() {
                self.stack.pop();
            }
            self.state.app = None;
            self.state.app_ask = None;
            self.state.app_job = None;
            self.settle_page();
            self.refresh();
            self.say(&texts::apps::uninstalled(l, &package), now);
        } else {
            self.refresh();
        }
    }
}

impl State {
    /// Whether the apps are within reach: the data partition is open and so
    /// are user 0's own files, which the sizes, clearing data and
    /// uninstalling all need.
    pub fn apps_reachable(&self) -> bool {
        self.data.storage_open()
    }

    /// The installed apps, as last read.
    pub fn app_list(&self) -> Option<&[InstalledApp]> {
        Some(self.apps.as_ref()?.as_ref().ok()?.as_slice())
    }

    /// The app at `at` in that list.
    pub fn app_at(&self, at: usize) -> Option<&InstalledApp> {
        self.app_list()?.get(at)
    }

    /// The app whose page is open, as the list shows it.
    pub fn app_chosen(&self) -> Option<&InstalledApp> {
        let package = self.app.as_deref()?;
        self.app_list()?.iter().find(|app| app.package == package)
    }

    /// Whether work on an app is under way.
    pub fn app_busy(&self) -> bool {
        self.app_job.as_ref().is_some_and(AppJob::running)
    }

    /// Whether the app's page may offer its actions now: the data is open,
    /// the list is not being read and no work is under way.
    pub fn app_actions_open(&self) -> bool {
        self.apps_reachable() && !self.apps_reading && !self.app_busy() && self.app_chosen().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::*;
    use crate::pages::Ctx;
    use std::path::PathBuf;

    fn installed(package: &str, uid: u32, system: bool, code: u64, data: u64, external: u64) -> InstalledApp {
        InstalledApp {
            package: package.into(),
            label: None,
            uid,
            system,
            installer: if system { "@system".into() } else { "com.xiaomi.market".into() },
            data_dir: format!("/data/user/0/{package}"),
            code_dirs: if code > 0 { vec![PathBuf::from(format!("/data/app/~~P==/{package}-AbCdEf12=="))] } else { Vec::new() },
            code_size: code,
            data_size: data,
            external_size: external,
        }
    }

    fn labelled(package: &str, label: &str, uid: u32, system: bool, code: u64, data: u64, external: u64) -> InstalledApp {
        InstalledApp { label: Some(label.into()), ..installed(package, uid, system, code, data, external) }
    }

    fn two() -> Vec<InstalledApp> {
        vec![installed("com.user.app", 10298, false, 1000, 2000, 300), installed("com.sys.app", 1000, true, 40, 50, 0)]
    }

    fn named() -> Vec<InstalledApp> {
        vec![labelled("com.user.app", "User App", 10298, false, 1000, 2000, 300), labelled("com.sys.app", "System App", 1000, true, 40, 50, 0)]
    }

    /// The apps page, the data partition open and its list read.
    fn page(f: &Fonts, i: &DeviceInfo) -> App {
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        app.state.data = Data::Open;
        app.refresh();
        tap(&mut app, f, i, Action::Open(Screen::Apps));
        app.set_apps(Ok(two()));
        app
    }

    /// The page of the app at `at` in that list.
    fn detail(f: &Fonts, i: &DeviceInfo, at: usize) -> App {
        let mut app = page(f, i);
        tap(&mut app, f, i, Action::OpenApp(at));
        assert_eq!(app.screen(), Screen::AppInfo);
        app
    }

    #[test]
    fn the_advanced_page_opens_the_apps_after_the_modules_and_asks_for_them() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        app.state.data = Data::Open;
        app.refresh();
        let fr = app.frame(&f, &i);
        let opens: Vec<Screen> = fr.hits.iter().filter_map(|h| match h.action {
            Action::Open(screen) => Some(screen),
            _ => None,
        }).collect();
        let modules = opens.iter().position(|screen| *screen == Screen::Modules).expect("the modules row");
        assert_eq!(opens[modules + 1], Screen::Apps, "the apps row follows the modules row");
        assert_eq!(tap(&mut app, &f, &i, Action::Open(Screen::Apps)), vec![Effect::ReadApps]);
        assert_eq!(app.screen(), Screen::Apps);
        assert!(app.state.apps_reading, "the page says it is reading until the runtime tells");
        assert!(app.frame(&f, &i).rows.is_none(), "no rows while there is nothing to list");
    }

    #[test]
    fn the_apps_ask_for_the_partition_first_and_open_once_user_0s_files_are() {
        let (f, i) = (fonts(), info());
        // Closed, the row opens the page that opens the partition, which
        // leads on to the apps once it has.
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        assert_eq!(tap(&mut app, &f, &i, Action::Open(Screen::Apps)), vec![Effect::OpenData]);
        assert_eq!(app.screen(), Screen::Decrypt);
        assert_eq!(app.state.decrypt_after, Some(Screen::Apps));
        app.key(Key::Back, 0);
        assert_eq!(app.screen(), Screen::Advanced);
        assert_eq!(app.state.decrypt_after, None);
        // Half an open partition: user 0's own files are closed, so the row
        // asks for them.
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        app.data_waiting(Some((0, Keys::Digits)));
        app.refresh();
        assert!(!app.state.apps_reachable());
        assert!(tap(&mut app, &f, &i, Action::Open(Screen::Apps)).is_empty(), "the page opens nothing by itself");
        assert_eq!(app.screen(), Screen::Decrypt);
        // Unlocked, the page asked for is the one shown, and it reads.
        app.data_waiting(None);
        assert_eq!(app.screen(), Screen::Apps);
        assert_eq!(app.arrive(), vec![Effect::ReadApps]);
        assert!(app.state.apps_reading);
    }

    #[test]
    fn the_list_shows_user_apps_before_system_ones_and_opens_one() {
        let (f, i) = (fonts(), info());
        let mut app = page(&f, &i);
        let fr = app.frame(&f, &i);
        let rows = fr.rows.as_ref().expect("the app rows");
        assert_eq!(rows.count(), 2);
        assert_eq!(rows.action.expect("the rows answer touch")(0), Action::OpenApp(0));
        assert!(rows.edges[0] >= app.theme().m.content_top);
        assert_eq!(tap(&mut app, &f, &i, Action::OpenApp(0)), Vec::<Effect>::new());
        assert_eq!(app.screen(), Screen::AppInfo);
        assert_eq!(app.state.app.as_deref(), Some("com.user.app"));
        let fr = app.frame(&f, &i);
        let acts: Vec<Action> = fr.hits.iter().map(|h| h.action).collect();
        assert!(acts.contains(&Action::AskApp(AppAsk::Clear)), "clearing data is offered: {acts:?}");
        assert!(acts.contains(&Action::AskApp(AppAsk::Uninstall)), "a user app can be uninstalled: {acts:?}");
        assert!(fr.hits.iter().all(|h| !matches!(h.action, Action::Confirm(_))), "no swipe shows before an action is asked");
    }

    #[test]
    fn an_apps_own_name_is_its_row_title_and_detail_header_with_its_package_kept_as_a_fact() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        app.state.data = Data::Open;
        app.refresh();
        tap(&mut app, &f, &i, Action::Open(Screen::Apps));
        app.set_apps(Ok(named()));
        let theme = app.theme();
        // The row is laid out for the display name: a long name wraps, a
        // short one does not.
        let row_height = |apps: Vec<InstalledApp>| {
            let rows = crate::applist::rows(&theme, &f, &apps, 0.0);
            rows.edges[1] - rows.edges[0]
        };
        let short = row_height(vec![labelled("com.user.app", "X", 10298, false, 1, 0, 0)]);
        let long = row_height(vec![labelled("com.user.app", "A rather long application name that needs a second line", 10298, false, 1, 0, 0)]);
        assert!(long > short, "the row follows the app name: {long} vs {short}");
        // The row draws the app name where the package name used to stand.
        let mut row = Canvas::new(W, short as u32);
        crate::canvas::watch_texts();
        crate::applist::row(&mut row, &theme, &f, Lang::Hans, &named()[0]);
        let drawn = crate::canvas::take_watched();
        assert!(drawn.drawn.iter().any(|text| text.text == "User App"), "the row title is the app name");
        assert!(drawn.drawn.iter().all(|text| text.text != "com.user.app"), "the row title is not the package name");
        // The page is headed by the app name; the package stays a fact in it.
        tap(&mut app, &f, &i, Action::OpenApp(0));
        assert_eq!(app.screen(), Screen::AppInfo);
        assert_eq!(&*app.frame(&f, &i).title, "User App");
        crate::canvas::watch_texts();
        let cx = Ctx { t: &theme, f: &f, info: &i, state: &app.state, term: None, band: None };
        let _ = crate::pages::render(Screen::AppInfo, &cx);
        let drawn = crate::canvas::take_watched();
        assert!(
            drawn.drawn.iter().any(|text| text.text == "com.user.app"),
            "the package stays a fact on the detail page: {:?}",
            drawn.drawn.iter().map(|text| &text.text).collect::<Vec<_>>()
        );
    }

    #[test]
    fn an_app_with_no_label_is_headed_by_its_package_name() {
        let (f, i) = (fonts(), info());
        let mut app = detail(&f, &i, 0);
        assert_eq!(&*app.frame(&f, &i).title, "com.user.app");
    }

    #[test]
    fn clearing_an_apps_data_asks_with_a_swipe_and_follows_the_work() {
        let (f, i) = (fonts(), info());
        let mut app = detail(&f, &i, 0);
        assert!(tap(&mut app, &f, &i, Action::AskApp(AppAsk::Clear)).is_empty());
        let fr = app.frame(&f, &i);
        assert!(fr.hits.iter().any(|h| h.action == Action::Confirm(Confirm::ClearAppData)), "the clear swipe is shown");
        assert!(fr.hits.iter().all(|h| h.action != Action::Confirm(Confirm::UninstallApp)), "one swipe at a time");
        assert_eq!(swipe(&mut app, &f, &i, Confirm::ClearAppData), vec![Effect::ClearAppData { package: "com.user.app".into() }]);
        let job = app.state.app_job.as_ref().expect("the page follows the work");
        assert_eq!((job.action, job.outcome.as_ref()), (AppAsk::Clear, None));
        // Going back is held while the work is under way.
        assert!(app.key(Key::Back, 1000).is_empty());
        assert_eq!(app.screen(), Screen::AppInfo);
        assert_eq!(toast(&app), Some("请等待完成后再返回"));
        // Done: the page says so, and reads the list again for the sizes.
        app.app_job_ended(AppEnd::Cleared { freed: 1234 }, 2000);
        assert_eq!(app.screen(), Screen::AppInfo);
        assert_eq!(app.state.app_job.as_ref().and_then(|job| job.outcome.clone()), Some(AppEnd::Cleared { freed: 1234 }));
        assert!(app.state.app_ask.is_none());
        app.apps_read_started();
        assert!(!app.state.app_actions_open());
        assert!(app.frame(&f, &i).hits.iter().all(|h| !matches!(h.action, Action::AskApp(_))), "no action while the list is read again");
        app.set_apps(Ok(vec![installed("com.user.app", 10298, false, 1000, 0, 0), installed("com.sys.app", 1000, true, 40, 50, 0)]));
        assert!(app.state.app_actions_open());
        assert_eq!(app.state.app_chosen().expect("the app").data_size, 0, "the new sizes are shown");
        assert!(app.frame(&f, &i).hits.iter().any(|h| h.action == Action::AskApp(AppAsk::Clear)));
    }

    #[test]
    fn uninstalling_a_user_app_asks_with_a_swipe_and_returns_to_the_list_without_it() {
        let (f, i) = (fonts(), info());
        let mut app = detail(&f, &i, 0);
        assert!(tap(&mut app, &f, &i, Action::AskApp(AppAsk::Uninstall)).is_empty());
        assert!(app.frame(&f, &i).hits.iter().any(|h| h.action == Action::Confirm(Confirm::UninstallApp)));
        assert_eq!(swipe(&mut app, &f, &i, Confirm::UninstallApp), vec![Effect::UninstallApp { package: "com.user.app".into() }]);
        app.app_job_ended(AppEnd::Uninstalled { freed: 3000 }, 1000);
        assert_eq!(app.screen(), Screen::Apps, "the app's page gives way to the list");
        assert!(app.state.app.is_none() && app.state.app_job.is_none());
        assert_eq!(app.state.app_list().expect("the list").iter().map(|a| a.package.as_str()).collect::<Vec<_>>(), ["com.sys.app"]);
        assert_eq!(toast(&app), Some("已卸载 com.user.app"));
    }

    #[test]
    fn a_system_app_offers_no_uninstall_and_clearing_its_data_is_still_offered() {
        let (f, i) = (fonts(), info());
        let mut app = detail(&f, &i, 1);
        let fr = app.frame(&f, &i);
        assert!(fr.hits.iter().any(|h| h.action == Action::AskApp(AppAsk::Clear)));
        assert!(fr.hits.iter().all(|h| h.action != Action::AskApp(AppAsk::Uninstall)), "a system app is never offered an uninstall");
        assert!(app.act(Action::AskApp(AppAsk::Uninstall), 0).is_empty(), "a system app is not asked to be uninstalled");
        assert!(app.state.app_ask.is_none());
        assert!(app.confirmed(Confirm::UninstallApp, 0).is_empty(), "a swipe the page does not offer does nothing");
        assert!(app.confirmed(Confirm::ClearAppData, 0).is_empty(), "nothing is done before the clear is asked for");
        assert!(app.state.app_job.is_none());
    }

    #[test]
    fn a_failed_action_stays_on_the_apps_page_and_says_why() {
        let (f, i) = (fonts(), info());
        let mut app = detail(&f, &i, 0);
        tap(&mut app, &f, &i, Action::AskApp(AppAsk::Uninstall));
        swipe(&mut app, &f, &i, Confirm::UninstallApp);
        app.app_job_ended(AppEnd::Failed("com.user.app is a system app and cannot be uninstalled".into()), 500);
        assert_eq!(app.screen(), Screen::AppInfo);
        assert_eq!(toast(&app), Some("com.user.app is a system app and cannot be uninstalled"));
        assert!(matches!(app.state.app_job.as_ref().and_then(|job| job.outcome.as_ref()), Some(AppEnd::Failed(_))));
        assert!(app.state.app_ask.is_none());
        assert!(app.frame(&f, &i).hits.iter().any(|h| h.action == Action::AskApp(AppAsk::Clear)), "another try is offered");
    }

    #[test]
    fn an_apps_action_with_the_data_closed_opens_the_partition_and_comes_back() {
        let (f, i) = (fonts(), info());
        let mut app = detail(&f, &i, 0);
        app.state.data = Data::Locked { user: 0, keys: Keys::Digits, checking: false };
        app.refresh();
        assert!(app.frame(&f, &i).hits.iter().all(|h| !matches!(h.action, Action::AskApp(_))), "no action while user 0's files are closed");
        // A half-open partition asks for the screen lock, which is the
        // decrypt page's own question; the partition is opened already.
        assert!(app.act(Action::AskApp(AppAsk::Clear), 0).is_empty());
        assert_eq!(app.screen(), Screen::Decrypt);
        assert_eq!(app.state.decrypt_after, Some(Screen::AppInfo));
        app.data_waiting(None);
        assert_eq!(app.screen(), Screen::AppInfo);
        assert_eq!(app.state.app.as_deref(), Some("com.user.app"));
    }

    #[test]
    fn a_list_that_could_not_be_read_is_said_and_asked_for_again() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        app.state.data = Data::Open;
        app.refresh();
        tap(&mut app, &f, &i, Action::Open(Screen::Apps));
        app.set_apps(Err("read /data/system/packages.list: Permission denied".into()));
        assert!(!app.state.apps_reading);
        let fr = app.frame(&f, &i);
        assert!(fr.rows.is_none());
        assert!(fr.hits.iter().any(|h| h.action == Action::RefreshApps));
        assert_eq!(tap(&mut app, &f, &i, Action::RefreshApps), vec![Effect::ReadApps]);
        assert!(app.state.apps_reading);
    }

    #[test]
    fn hundreds_of_apps_are_laid_out_row_by_row_on_a_page_a_screen_tall() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        app.state.data = Data::Open;
        let mut apps: Vec<InstalledApp> = (0..250).map(|k| installed(&format!("com.example.app{k:03}"), 10298 + k as u32, false, 1000, 2000, 0)).collect();
        apps.push(installed("com.sys.app", 1000, true, 40, 50, 0));
        app.refresh();
        tap(&mut app, &f, &i, Action::Open(Screen::Apps));
        app.set_apps(Ok(apps));
        let theme = app.theme();
        let (count, canvas_h, page_h, edges) = {
            let fr = app.frame(&f, &i);
            let rows = fr.rows.as_ref().expect("the app rows");
            (rows.count(), fr.canvas.h, fr.height(&theme), rows.edges.clone())
        };
        assert_eq!(count, 251);
        assert!(canvas_h <= H, "the page canvas stays at most a screen tall; its rows make the height");
        assert!(page_h > 250.0 * 200.0, "the page is as tall as the rows made it");
        // A row far down draws from its own app alone.
        let cx = Ctx { t: &theme, f: &f, info: &i, state: &app.state, term: None, band: None };
        let height = |at: usize| (edges[at + 1] - edges[at]) as u32;
        let mut far = Canvas::new(W, height(200));
        crate::pages::row(Screen::Apps, &cx, 200, &mut far);
        let mut other = Canvas::new(W, height(201));
        crate::pages::row(Screen::Apps, &cx, 201, &mut other);
        assert!(far.data != other.data, "two rows draw their own packages");
        assert!(far.data.iter().any(|&px| px != 0), "the row is drawn");
    }
}
