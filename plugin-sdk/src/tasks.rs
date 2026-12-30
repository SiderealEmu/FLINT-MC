//! Doing things later, and waiting for answers, without keeping numbers.
//!
//! What a plugin asks the server for comes back to a function of its own: a timer to
//! [`Plugin::on_timer`](crate::Plugin::on_timer), a form to
//! [`Plugin::on_form_response`](crate::Plugin::on_form_response), each with the number that the question got. That is all
//! there is to it for one timer. With several, or with things that follow each other, say here what is to be done instead:
//!
//! <!-- code: struct Duel; impl Plugin for Duel { fn enable() -> Result<Self, String> { any() } }
//! impl Duel { fn begin(&mut self) {} fn count(&mut self) {} } -->
//! ```ignore
//! tasks::after(100, |me: &mut Duel| me.begin());               // in five seconds
//! let clock = tasks::every(20, |me: &mut Duel| me.count());    // each second, until `clock.cancel()`
//!
//! tasks::start(async move {
//!     for left in [3, 2, 1] {
//!         player.send_title(&left.to_string(), "");
//!         tasks::sleep(20).await;
//!     }
//!     if tasks::ask(&player, &Form::confirm("Ready?", "", "Yes", "No")).await? == FormResponse::Confirmed(true) {
//!         tasks::with(|me: &mut Duel| me.begin());
//!     }
//!     Ok(())
//! });
//! ```
//!
//! A task goes on while the game does. So nothing in it is a reference to the plugin: [`with`] lends it for a moment, and
//! what a task holds may be out of date after an `await` (look a player up again with `server::get_player`). An error that
//! `?` hands on ends the task and goes into the server's log. When the plugin stops, so do its tasks.
//!
//! The numbers of what is asked here do not come to the functions of [`Plugin`](crate::Plugin). Everything else does.

use crate::{Error, Form, FormResponse, FoundPlace, HttpRequest, HttpResponse, ItemMenu, MenuClick, MenuItem, Outcome, Player, Plugin, server};
use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

/// How a task, a timer or a command may end: with nothing, with a `Result<(), String>`, whose error is told, or with an
/// [`Outcome`].
pub trait Ending {
    #[doc(hidden)]
    fn end(self) -> Result<Outcome, String>;
}
impl Ending for () {
    fn end(self) -> Result<Outcome, String> {
        Ok(Outcome::Allow)
    }
}
impl Ending for Outcome {
    fn end(self) -> Result<Outcome, String> {
        Ok(self)
    }
}
impl Ending for Result<(), String> {
    fn end(self) -> Result<Outcome, String> {
        self.map(|()| Outcome::Allow)
    }
}

/// Something that was started here, to call it off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Task(Which);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Which {
    Timer(u32),
    Waits(u32),
}

impl Task {
    /// Call it off. Nothing happens if it is over.
    pub fn cancel(self) {
        match self.0 {
            Which::Timer(number) => {
                if KEPT.with_borrow_mut(|k| k.timers.remove(&number)).is_some() {
                    server::cancel_task(number);
                }
            }
            // (Dropped outside: what it waits for goes with it, which looks in here.)
            Which::Waits(number) => drop(KEPT.with_borrow_mut(|k| k.tasks.remove(&number))),
        }
    }
}

type Timed = Box<dyn FnMut(&mut dyn Plugin) -> Result<Outcome, String>>;
type Running = Pin<Box<dyn Future<Output = Result<Outcome, String>>>>;

/// What the server answers by a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Timer,
    Form,
    Http,
    Place,
    Job,
    Land,
}

struct Waiting {
    answer: Option<Box<dyn Any>>,
    waker: Option<Waker>,
    /// Whom the question went to: they may leave.
    player: Option<i32>,
}

#[derive(Default)]
struct Kept {
    /// By the server's number. None while it runs; the second: again and again.
    timers: HashMap<u32, (Option<Timed>, bool)>,
    /// None while it runs.
    tasks: HashMap<u32, Option<Running>>,
    last: u32,
    waiting: HashMap<(Kind, u32), Waiting>,
    menus: HashMap<u32, Shown>,
}

/// A menu that a task has open.
#[derive(Default)]
struct Shown {
    clicks: VecDeque<SlotClick>,
    /// What its open slots held as it went from the screen.
    left: Option<Vec<MenuItem>>,
    waker: Option<Waker>,
}

thread_local! {
    static KEPT: RefCell<Kept> = RefCell::default();
    /// The tasks that can go on.
    static READY: RefCell<VecDeque<u32>> = const { RefCell::new(VecDeque::new()) };
}

pub(crate) fn mine<P: Plugin>(plugin: &mut dyn Plugin) -> &mut P {
    let any: &mut dyn Any = plugin;
    any.downcast_mut().unwrap_or_else(|| panic!("what was to be done later takes a {}, which is not the plugin", std::any::type_name::<P>()))
}

fn kept(number: u32, again: bool, run: Timed) -> Task {
    KEPT.with_borrow_mut(|k| k.timers.insert(number, (Some(run), again)));
    Task(Which::Timer(number))
}

/// Do something once, this many ticks from now (20 are a second).
pub fn after<P: Plugin, E: Ending>(ticks: u32, run: impl FnOnce(&mut P) -> E + 'static) -> Task {
    let mut run = Some(run);
    kept(server::schedule(ticks, 0), false, Box::new(move |me| run.take().map_or(Ok(Outcome::Allow), |run| run(mine(me)).end())))
}

/// Do something again and again, each time this many ticks after the last, until the task is cancelled or the answer is
/// [`Outcome::Cancel`].
pub fn every<P: Plugin, E: Ending>(ticks: u32, mut run: impl FnMut(&mut P) -> E + 'static) -> Task {
    let ticks = ticks.max(1);
    kept(server::schedule(ticks, ticks), true, Box::new(move |me| run(mine(me)).end()))
}

/// Do something whenever a clock on the wall shows one of these times, until the task is cancelled or the answer is
/// [`Outcome::Cancel`]: `tasks::at(&["fri 20:00"], |me: &mut Events| me.party())?`. What a time looks like is said at
/// [`server::schedule_at`].
pub fn at<P: Plugin, E: Ending>(times: &[&str], mut run: impl FnMut(&mut P) -> E + 'static) -> Result<Task, String> {
    let number = server::schedule_at(times)?;
    Ok(kept(number, true, Box::new(move |me| run(mine(me)).end())))
}

/// Start something that takes its time: `tasks::start(async move { ... })`. It begins as soon as the plugin is done with what it
/// is doing now.
pub fn start<E: Ending>(task: impl Future<Output = E> + 'static) -> Task {
    let number = KEPT.with_borrow_mut(|k| {
        k.last = k.last.wrapping_add(1);
        k.tasks.insert(k.last, Some(Box::pin(async move { task.await.end() })));
        k.last
    });
    READY.with_borrow_mut(|r| r.push_back(number));
    Task(Which::Waits(number))
}

/// In a task: the plugin, for as long as the function runs. `let coins = tasks::with(|me: &mut Bank| me.coins(&uuid));`
///
/// Only in a task, not in a function that has the plugin already.
pub fn with<P: Plugin, R>(run: impl FnOnce(&mut P) -> R) -> R {
    crate::rt::lend(|me| run(mine(me)))
}

/// An answer that comes later: `await` it in a [task](start). The question is asked at once, so several can be on their way.
#[must_use = "nobody hears the answer unless it is awaited"]
pub struct Answer<T> {
    asked: Kind,
    /// Or why it could not be asked.
    number: Result<u32, String>,
    of: PhantomData<fn() -> T>,
}

impl<T: 'static> Answer<T> {
    fn to<E: Into<String>>(asked: Kind, number: Result<u32, E>, player: Option<i32>) -> Answer<T> {
        let number = number.map_err(Into::into);
        if let Ok(number) = number {
            KEPT.with_borrow_mut(|k| k.waiting.insert((asked, number), Waiting { answer: None, waker: None, player }));
        }
        Answer { asked, number, of: PhantomData }
    }
}

impl<T: 'static> Future for Answer<T> {
    type Output = Result<T, String>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let number = match &self.number {
            Ok(number) => *number,
            Err(why) => return Poll::Ready(Err(why.clone())),
        };
        KEPT.with_borrow_mut(|k| {
            let Some(waiting) = k.waiting.get_mut(&(self.asked, number)) else { return Poll::Ready(Err("this was answered before".into())) };
            let Some(answer) = waiting.answer.take() else {
                waiting.waker = Some(cx.waker().clone());
                return Poll::Pending;
            };
            k.waiting.remove(&(self.asked, number));
            Poll::Ready(answer.downcast::<Result<T, String>>().map_or_else(|_| Err("this is another answer".into()), |a| *a))
        })
    }
}

impl<T> Drop for Answer<T> {
    fn drop(&mut self) {
        let Ok(number) = self.number else { return };
        let gone = KEPT.with_borrow_mut(|k| k.waiting.remove(&(self.asked, number)));
        if self.asked == Kind::Timer && gone.is_some_and(|w| w.answer.is_none()) {
            server::cancel_task(number);
        }
    }
}

/// Wait: `tasks::sleep(20).await` goes on a second later.
pub async fn sleep(ticks: u32) {
    let _ = Answer::<()>::to(Kind::Timer, Ok::<u32, String>(server::schedule(ticks, 0)), None).await;
}

/// Show a player a form and wait for the answer. It is [`FormResponse::Closed`] also when they leave.
pub fn ask(player: &Player, form: &Form) -> Answer<FormResponse> {
    // (Who leaves answers nothing. The plugin need not care for that itself.)
    let shown = server::hear("on_quit", true).and_then(|()| player.show_form(form));
    Answer::to(Kind::Form, shown, Some(player.id))
}

/// Send a web request and wait for the answer. One with an error status (404, 500) is an answer too; the error says why
/// there is none.
pub fn fetch(request: HttpRequest) -> Answer<HttpResponse> {
    Answer::to(Kind::Http, request.send(), None)
}

/// Do a [job](Plugin::run_job) on another core and wait for what it comes to.
pub fn job(name: &str, input: &[u8]) -> Answer<Vec<u8>> {
    Answer::to(Kind::Job, server::start_job(name, input), None)
}

/// Wait for a place that [`BlockPos::find_structure`](crate::BlockPos::find_structure) or
/// [`BlockPos::find_biome`](crate::BlockPos::find_biome) looks for: `tasks::place(pos.find_biome("cherry_grove")).await?`.
/// None: there is none near enough.
pub fn place(looked_for: Result<u32, Error>) -> Answer<Option<FoundPlace>> {
    Answer::to(Kind::Place, looked_for, None)
}

/// Wait for land that `server::renew_land` makes anew: `tasks::land(server::renew_land(low, high, true)).await?` says how many
/// blocks changed.
pub fn land(renewed: Result<u32, Error>) -> Answer<u32> {
    Answer::to(Kind::Land, renewed, None)
}

/// A click on a slot of an [item menu](open).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotClick {
    /// Counted from 0 at the top left.
    pub slot: u32,
    pub click: MenuClick,
}

/// An item menu on a player's screen, whose clicks a task waits for ([`open`]).
pub struct OpenMenu {
    number: u32,
    player: i32,
}

/// Show a player an [item menu](ItemMenu), and wait for the clicks:
///
/// <!-- code: let menu: ItemMenu; async fn sell(to: &Player, slot: u32) -> Result<(), String> { any() } -->
/// ```ignore
/// tasks::start(async move {
///     let mut shop = tasks::open(&player, &menu)?;
///     while let Some(click) = shop.click().await {
///         match click.slot {
///             26 => shop.close(),
///             slot => sell(&player, slot).await?,
///         }
///     }
///     Ok(())
/// });
/// ```
///
/// Clicks that come while the task is at something else wait for it. What is asked and has to be answered at once
/// ([`Plugin::on_menu_take`](crate::Plugin::on_menu_take)) comes to the plugin as ever, with the menu's [`number`](OpenMenu::number).
pub fn open(player: &Player, menu: &ItemMenu) -> Result<OpenMenu, String> {
    let number = player.show_menu(menu)?;
    KEPT.with_borrow_mut(|k| k.menus.insert(number, Shown::default()));
    Ok(OpenMenu { number, player: player.id })
}

impl OpenMenu {
    /// The next click. None once the menu is gone from the screen, whatever the reason: they closed it or left, another took its
    /// place, or [`close`](OpenMenu::close).
    pub async fn click(&mut self) -> Option<SlotClick> {
        std::future::poll_fn(|cx| {
            KEPT.with_borrow_mut(|k| {
                let Some(shown) = k.menus.get_mut(&self.number) else { return Poll::Ready(None) };
                let click = shown.clicks.pop_front();
                if click.is_some() || shown.left.is_some() {
                    return Poll::Ready(click);
                }
                shown.waker = Some(cx.waker().clone());
                Poll::Pending
            })
        })
        .await
    }

    /// The number the server knows it by.
    pub fn number(&self) -> u32 {
        self.number
    }

    /// What is in its open slots, or was as it went from the screen.
    pub fn items(&self) -> Vec<MenuItem> {
        let left = KEPT.with_borrow(|k| k.menus.get(&self.number).and_then(|shown| shown.left.clone()));
        left.unwrap_or_else(|| server::menu_items(self.player))
    }

    /// Take it from the screen. (It stays there when this is dropped, and its clicks come to
    /// [`Plugin::on_menu_click`](crate::Plugin::on_menu_click) then.)
    pub fn close(&self) {
        if KEPT.with_borrow(|k| k.menus.get(&self.number).is_some_and(|shown| shown.left.is_none())) {
            _ = server::close_menu(self.player);
        }
    }
}

impl Drop for OpenMenu {
    fn drop(&mut self) {
        let gone = KEPT.with_borrow_mut(|k| k.menus.remove(&self.number));
        drop(gone);
    }
}

/// Something happened to a menu: a click, or it is gone with these items. Whether it is a task's.
pub(crate) fn menu(number: u32, news: Result<SlotClick, Vec<MenuItem>>) -> bool {
    let waker = KEPT.with_borrow_mut(|k| {
        let shown = k.menus.get_mut(&number)?;
        match news {
            Ok(click) => shown.clicks.push_back(click),
            Err(items) => shown.left = Some(items),
        }
        Some(shown.waker.take())
    });
    waker.as_ref().and_then(|w| w.as_ref()).into_iter().for_each(Waker::wake_by_ref);
    turn();
    waker.is_some()
}

struct Awake(u32);

impl Wake for Awake {
    fn wake(self: Arc<Self>) {
        READY.with_borrow_mut(|r| {
            if !r.contains(&self.0) {
                r.push_back(self.0);
            }
        });
    }
}

/// Everything that can go on does. (After each call into the plugin.)
pub(crate) fn turn() {
    while let Some(number) = READY.with_borrow_mut(VecDeque::pop_front) {
        let Some(mut task) = KEPT.with_borrow_mut(|k| k.tasks.get_mut(&number)?.take()) else { continue };
        let waker = Waker::from(Arc::new(Awake(number)));
        let end = task.as_mut().poll(&mut Context::from_waker(&waker));
        if let Poll::Ready(end) = end {
            KEPT.with_borrow_mut(|k| k.tasks.remove(&number));
            tell(end);
        } else {
            // (Unless it called itself off.)
            let gone = KEPT.with_borrow_mut(|k| match k.tasks.get_mut(&number) {
                Some(place) => place.replace(task),
                None => Some(task),
            });
            drop(gone);
        }
    }
}

fn tell(end: Result<Outcome, String>) -> Outcome {
    end.unwrap_or_else(|why| {
        crate::error!("{why}");
        Outcome::Allow
    })
}

/// Whether a task waits for this answer.
pub(crate) fn waits(asked: Kind, number: u32) -> bool {
    KEPT.with_borrow(|k| k.waiting.contains_key(&(asked, number)))
}

/// The answer to something that [`waits`].
pub(crate) fn answered<T: 'static>(asked: Kind, number: u32, answer: Result<T, String>) {
    let waker = KEPT.with_borrow_mut(|k| {
        let waiting = k.waiting.get_mut(&(asked, number))?;
        waiting.answer = Some(Box::new(answer));
        waiting.waker.take()
    });
    if let Some(waker) = waker {
        waker.wake();
    }
    turn();
}

/// A timer rings. Whether it is one of these.
pub(crate) fn rings(number: u32) -> bool {
    if waits(Kind::Timer, number) {
        answered(Kind::Timer, number, Ok(()));
        return true;
    }
    let ours = KEPT.with_borrow_mut(|k| {
        let (run, again) = k.timers.get_mut(&number)?;
        Some((run.take()?, *again))
    });
    let Some((mut run, again)) = ours else { return false };
    let end = tell(crate::rt::lend(|me| run(me)));
    let over = !again || end == Outcome::Cancel;
    let kept = KEPT.with_borrow_mut(|k| {
        if over {
            k.timers.remove(&number).is_some()
        } else if let Some(timer) = k.timers.get_mut(&number) {
            timer.0 = Some(run);
            true
        } else {
            false
        }
    });
    if again && over && kept {
        server::cancel_task(number);
    }
    turn();
    true
}

/// A player left: they answer nothing any more. Whether anybody else is still being asked, for whom this has to be heard.
pub(crate) fn left(player: i32) -> bool {
    let forms: Vec<(u32, Option<i32>)> = KEPT.with_borrow(|k| k.waiting.iter().filter(|(w, _)| w.0 == Kind::Form).map(|(w, a)| (w.1, a.player)).collect());
    for (number, _) in forms.iter().filter(|(_, asked)| *asked == Some(player)) {
        answered(Kind::Form, *number, Ok(FormResponse::Closed));
    }
    KEPT.with_borrow(|k| k.waiting.keys().any(|w| w.0 == Kind::Form))
}

/// The plugin stops.
pub(crate) fn stop() {
    drop(KEPT.take());
    READY.take();
}
