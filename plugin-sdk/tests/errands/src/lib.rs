//! Does all that `flint_plugin::tasks` can do, one errand at a time: `/errand <what>`. For the tests of the SDK; a plugin to
//! read is `examples/wishes`.

use flint_plugin::prelude::*;
use flint_plugin::tasks::Task;

#[derive(Default)]
struct Errands {
    rounds: u32,
    clock: Option<Task>,
    /// Asked for without `tasks`.
    timer: u32,
    form: u32,
}

fn say(what: &str) {
    server::broadcast(what);
}

fn yes_or_no(question: &str) -> Form {
    Form::confirm(question, "", "Yes", "No")
}

impl Errands {
    fn errand(&mut self, call: &Call) -> Result<(), String> {
        match call.text("what").unwrap_or_default() {
            "after" => {
                tasks::after(10, |_: &mut Errands| say("half a second later"));
                tasks::after(0, |_: &mut Errands| Err("this one failed".to_string()));
            }
            "every" => {
                self.rounds = 0;
                tasks::every(5, |me: &mut Errands| {
                    me.rounds += 1;
                    say(&format!("round {}", me.rounds));
                    if me.rounds == 3 { Outcome::Cancel } else { Outcome::Allow }
                });
            }
            // Called off from outside, and by itself.
            "stop" => {
                tasks::after(5, |_: &mut Errands| say("wrong: a timer")).cancel();
                tasks::start(async { say("wrong: a task") }).cancel();
                let sleeps = tasks::start(async {
                    tasks::sleep(10).await;
                    say("wrong: it slept on");
                });
                tasks::after(5, move |_: &mut Errands| sleeps.cancel());
                self.rounds = 0;
                self.clock = Some(tasks::every(1, |me: &mut Errands| {
                    me.rounds += 1;
                    me.clock.take().into_iter().for_each(Task::cancel);
                }));
                tasks::after(20, |me: &mut Errands| say(&format!("all quiet after {} round", me.rounds)));
            }
            "at" => _ = tasks::at(&["fri 20:00"], |_: &mut Errands| say("it is eight"))?,
            "never" => _ = tasks::at(&["half past nine"], |_: &mut Errands| ())?,
            // Asked at once, so they take as long as the longest.
            "together" => {
                _ = tasks::start(async {
                    let began = server::current_tick();
                    let (long, short) = (tasks::place(BlockPos::new(0, 0, 0).find_structure("#village")), tasks::job("double", &[21]));
                    let doubled = short.await?;
                    let found = long.await?.is_some();
                    tasks::sleep(10).await;
                    say(&format!("{doubled:?}, a village: {found}, in half a second or more: {}", server::current_tick() >= began + 10));
                    Ok(())
                })
            }
            "job" => _ = tasks::start(async { tasks::job("nonsense", &[]).await.map(|_| say("wrong: it worked")) }),
            "fetch" => {
                _ = tasks::start(async {
                    // (Nothing listens there.)
                    let end = tasks::fetch(HttpRequest::get("http://127.0.0.1:9/")).await;
                    say(&format!("the web answers: {}", end.is_ok()));
                    // (Nobody allowed it.)
                    tasks::fetch(HttpRequest::get("http://example.org/")).await.map(|_| ())
                })
            }
            "land" => {
                _ = tasks::start(async {
                    let at = BlockPos::new(3, -61, 3);
                    server::set_block(at, "minecraft:gold_block")?;
                    let changed = tasks::land(server::renew_land(at, at, true)).await?;
                    say(&format!("{changed} block as it was: {}", server::get_block(at).starts_with("minecraft:grass_block")));
                    Ok(())
                })
            }
            "ask" => {
                let me = call.me()?.clone();
                tasks::start(async move {
                    let answer = tasks::ask(&me, &yes_or_no("Tea?")).await?;
                    say(&format!("{}: {answer:?}", me.name));
                    Ok(())
                });
            }
            // A task in a task, and the plugin's own ways beside it.
            "both" => {
                let me = call.me()?.clone();
                self.timer = server::schedule(10, 0);
                self.form = me.show_form(&yes_or_no("Coffee?"))?;
                tasks::start(async move {
                    tasks::sleep(10).await;
                    let rounds = tasks::with(|me: &mut Errands| {
                        me.rounds = 7;
                        tasks::start(async { say(&format!("and the inner one: {}", tasks::with(|me: &mut Errands| me.rounds))) });
                        me.rounds
                    });
                    say(&format!("the outer one: {rounds}"));
                });
            }
            "usage" => return Err("there is no such errand".into()),
            _ => {}
        }
        Ok(())
    }
}

impl Plugin for Errands {
    fn enable() -> Result<Self, String> {
        let all = ["after", "every", "stop", "at", "never", "together", "job", "fetch", "land", "ask", "both", "usage"];
        Command::new("errand").alias("run").form([part::choice("what", &all)]).run(Errands::errand)?;
        Command::new("shrug").run(|_: &mut Errands, _| Outcome::Cancel)?;
        Command::new("plain").register()?;
        tasks::start(async {
            tasks::sleep(1).await;
            flint_plugin::info!("the plugin is there: {}", tasks::with(|me: &mut Errands| me.rounds) == 0);
        });
        Ok(Errands::default())
    }

    fn on_command(&mut self, _sender: CommandSender, command: String, _args: Vec<String>) -> Outcome {
        say(&format!("on_command: {command}"));
        Outcome::Allow
    }

    fn on_timer(&mut self, task: u32) -> Outcome {
        say(&format!("on_timer: {}", task == self.timer));
        Outcome::Allow
    }

    fn on_form_response(&mut self, _player: Player, form: u32, response: FormResponse) -> Outcome {
        say(&format!("on_form_response: {} {response:?}", form == self.form));
        Outcome::Allow
    }

    fn on_job_done(&mut self, _job: u32, name: String, _end: Result<Vec<u8>, String>) -> Outcome {
        say(&format!("wrong: on_job_done: {name}"));
        Outcome::Allow
    }

    fn run_job(name: String, input: Vec<u8>) -> Result<Vec<u8>, String> {
        if name == "double" { Ok(input.iter().map(|n| n * 2).collect()) } else { Err(format!("nobody knows how to do {name}")) }
    }
}

flint_plugin::export!(Errands);
