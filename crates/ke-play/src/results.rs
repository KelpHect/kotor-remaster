use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

use ke_formats::{Game, ResRef};

use crate::original::Comparison;
use crate::player::Player;
use crate::troubles::{Trouble, TroubleKind};
use crate::visit::Visit;

/// How far both games can be played, as a page to read: the routes, then the modules, then everything that went wrong.
#[derive(Debug, Default)]
pub struct Results {
    routes: Vec<RouteResult>,
    visits: Vec<(Game, Vec<Visit>)>,
    comparisons: Vec<Comparison>,
}

/// How recorded runs of scripts of the original compare with ours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Runs {
    /// How many are recorded.
    pub all: u32,
    /// How many called the same actions as one of ours.
    pub same: u32,
    /// How many of these did so when ours played the module for the first time.
    pub at_once: u32,
    /// How many of the others got another random number before they went another way.
    pub by_chance: u32,
    /// How many of the others found a flag that only a missing saved game can have set.
    pub by_save: u32,
}

impl Runs {
    /// How many go another way for no known reason.
    pub fn open(&self) -> u32 {
        self.all - self.same - self.by_chance - self.by_save
    }
}

/// How a route ended.
#[derive(Debug)]
struct RouteResult {
    route: String,
    outcome: String,
    has_passed: bool,
    done: usize,
    lines: usize,
    helped: usize,
    troubles: Vec<Trouble>,
}

impl Results {
    /// Adds a route that was played to its end.
    pub fn add_route(&mut self, route: &str, player: &Player) {
        let failed = player.lines().last().filter(|line| !line.passed);
        let outcome = failed.map(|line| format!("line {}, `{}`: {}", line.line, line.text, line.detail));
        self.routes.push(RouteResult {
            route: route.to_owned(),
            outcome: outcome
                .unwrap_or_else(|| player.lines().last().map(|line| line.module.to_string()).unwrap_or_default()),
            has_passed: player.has_passed(),
            done: player.lines().iter().filter(|line| line.passed).count(),
            lines: player.length(),
            helped: player.helped().len(),
            troubles: player.troubles().list(),
        });
    }

    /// Adds a route that could not go on for a reason outside of its lines.
    pub fn add_broken_route(&mut self, route: &str, problem: impl fmt::Display) {
        self.routes.push(RouteResult {
            route: route.to_owned(),
            outcome: problem.to_string(),
            has_passed: false,
            done: 0,
            lines: 0,
            helped: 0,
            troubles: Vec::new(),
        });
    }

    /// Adds the visits of the modules of a game.
    pub fn add_visits(&mut self, game: Game, visits: Vec<Visit>) {
        self.visits.push((game, visits));
    }

    /// Adds comparisons with the original.
    pub fn add_comparisons(&mut self, comparisons: impl IntoIterator<Item = Comparison>) {
        self.comparisons.extend(comparisons);
    }

    /// How the recorded runs of scripts compare with ours.
    pub fn runs(&self) -> Runs {
        self.comparisons.iter().fold(Runs::default(), |runs, module| Runs {
            all: runs.all + module.runs,
            same: runs.same + module.same,
            at_once: runs.at_once + module.at_once,
            by_chance: runs.by_chance + module.by_chance,
            by_save: runs.by_save + module.by_save,
        })
    }

    /// How many routes were played to their end, and how many there are.
    pub fn routes(&self) -> (usize, usize) {
        (self.routes.iter().filter(|route| route.has_passed).count(), self.routes.len())
    }

    /// How many modules could be visited without anything going wrong, and how many there are.
    pub fn modules(&self) -> (usize, usize) {
        let visits = || self.visits.iter().flat_map(|(_, visits)| visits);
        (visits().filter(|visit| visit.error.is_none() && visit.troubles.is_empty()).count(), visits().count())
    }

    /// The page, in Markdown.
    pub fn page(&self) -> String {
        let mut page = String::from("# How far the games can be played\n");
        // Writing to a string can't fail.
        let _ = self.write_routes(&mut page);
        for (game, visits) in &self.visits {
            let _ = write_visits(&mut page, *game, visits);
        }
        let _ = self.write_comparisons(&mut page);
        let _ = self.write_troubles(&mut page);
        page
    }

    fn write_routes(&self, page: &mut String) -> fmt::Result {
        if self.routes.is_empty() {
            return Ok(());
        }
        let (passed, all) = self.routes();
        writeln!(page, "\n## Routes: {passed} of {all} to the end\n")?;
        writeln!(page, "| route | lines | ends | help | troubles |\n|---|---|---|---|---|")?;
        for RouteResult { route, outcome, has_passed, done, lines, helped, troubles } in &self.routes {
            let outcome = if *has_passed { format!("in {outcome}") } else { format!("**fails** {}", cell(outcome)) };
            writeln!(page, "| {route} | {done}/{lines} | {outcome} | {helped} | {} |", count(troubles))?;
        }
        Ok(())
    }

    /// Where scripts go another way than in the original.
    fn write_comparisons(&self, page: &mut String) -> fmt::Result {
        if self.comparisons.is_empty() {
            return Ok(());
        }
        let runs = self.runs();
        let Runs { all, same, at_once, by_chance, by_save } = runs;
        writeln!(page, "\n## Compared with the original: {same} of {all} runs of scripts call the same\n")?;
        writeln!(
            page,
            "{at_once} of them did so when ours played the modules for the first time, the rest when it played them again with other \
             random numbers, up to {} times in all. {by_chance} others got another random number before they went another way. \
             {by_save} found a flag of an object set (K1 0x0053b760) that no script of the recording sets, so it came with a saved \
             game that is missing. {} are open.\n",
            crate::OriginalRecording::TRIES,
            runs.open()
        )?;
        writeln!(
            page,
            "| module | runs | the same | at the first time | by chance | by the save | began with |\n|---|---|---|---|---|---|---|"
        )?;
        for Comparison { module, runs, same, at_once, by_chance, by_save, missing_save, .. } in &self.comparisons {
            let start = missing_save.as_ref().map(|save| format!("a new campaign, the save {save} is missing"));
            writeln!(
                page,
                "| {module} | {runs} | {same} | {at_once} | {by_chance} | {by_save} | {} |",
                start.unwrap_or_default()
            )?;
        }
        let mut differences: BTreeMap<_, (u32, Vec<&str>)> = BTreeMap::new();
        for module in &self.comparisons {
            for script in &module.scripts {
                for difference in &script.differences {
                    let after = cell(&difference.original_before.join(", "));
                    let key = (
                        (difference.after_chance, difference.after_save),
                        &script.script,
                        after,
                        &difference.original,
                        &difference.ours,
                    );
                    let entry = differences.entry(key).or_default();
                    entry.0 += difference.runs;
                    entry.1.push(module.module.as_str());
                }
            }
        }
        let mut differences: Vec<_> = differences.into_iter().collect();
        differences.sort_by_key(|((reason, ..), (count, _))| (*reason, std::cmp::Reverse(*count)));
        writeln!(
            page,
            "\nThe ways that other runs went, with the last calls before in the original. Those with a known reason come last.\n"
        )?;
        writeln!(page, "| script | after | the original | ours | runs | in |\n|---|---|---|---|---|---|")?;
        for ((reason, script, after, original, ours), (count, modules)) in differences {
            let reason = match reason {
                (true, _) => " (chance)",
                (_, true) => " (the save)",
                _ => "",
            };
            writeln!(page, "| {script} | {after}{reason} | {original} | {ours} | {count} | {} |", first(&modules))?;
        }
        Ok(())
    }

    /// Every trouble once, with the places where it happened.
    fn write_troubles(&self, page: &mut String) -> fmt::Result {
        let mut found: BTreeMap<(TroubleKind, &str), (u32, Vec<&str>)> = BTreeMap::new();
        let routes = self.routes.iter().map(|route| (route.route.as_str(), &route.troubles));
        let visits = self.visits.iter().flat_map(|(_, visits)| visits);
        let visits = visits.map(|visit| (visit.module.as_str(), &visit.troubles));
        for (place, troubles) in routes.chain(visits) {
            for trouble in troubles {
                let entry = found.entry((trouble.kind, &trouble.what)).or_default();
                entry.0 += trouble.count;
                entry.1.push(place);
            }
        }
        let mut found: Vec<_> = found.into_iter().collect();
        found.sort_by_key(|(_, (count, places))| (std::cmp::Reverse(places.len()), std::cmp::Reverse(*count)));
        writeln!(page, "\n## What goes wrong: {} kinds of trouble\n", found.len())?;
        writeln!(page, "| what | places | times | first in |\n|---|---|---|---|")?;
        for ((kind, what), (count, places)) in found {
            let what = match kind {
                TroubleKind::NoHandler => format!("nobody has written `{what}`"),
                TroubleKind::NoFile => format!("no file for `{what}`"),
                TroubleKind::Fault => cell(what),
                TroubleKind::OfTheGame => format!("in the original, too: {}", cell(what)),
            };
            writeln!(page, "| {what} | {} | {count} | {} |", places.len(), first(&places))?;
        }
        Ok(())
    }
}

fn write_visits(page: &mut String, game: Game, visits: &[Visit]) -> fmt::Result {
    let opened = visits.iter().filter(|visit| visit.error.is_none()).count();
    let quiet = visits.iter().filter(|visit| visit.error.is_none() && visit.troubles.is_empty()).count();
    let slow: Vec<ResRef> = visits.iter().filter(|visit| visit.slow > 0).map(|visit| visit.module).collect();
    writeln!(page, "\n## {game}: {opened} of {} modules go on, {quiet} without trouble\n", visits.len())?;
    let (points, reached) = visits.iter().fold((0, 0), |(all, here), visit| (all + visit.points, here + visit.reached));
    writeln!(
        page,
        "The player came to {reached} of {points} points of the areas' paths. {} modules have steps longer than a",
        slow.len()
    )?;
    writeln!(page, "millisecond.\n")?;
    writeln!(
        page,
        "| module | points | troubles | step, ms | longest | slow | the first time | grows by | loads in, ms | the first point that nobody gets to |"
    )?;
    writeln!(page, "|---|---|---|---|---|---|---|---|---|---|")?;
    for visit in visits {
        let Visit { module, points, reached, mean, longest, slow, longest_first, early_size, late_size, .. } = visit;
        let (loading, missed) = (visit.loading, visit.missed.first().map_or("", String::as_str));
        let led_to = visit.led_to.map(|module| format!(", led to {module}")).unwrap_or_default();
        let troubles = visit.error.as_ref().map(|error| format!("**{}**", cell(error)));
        let troubles = troubles.unwrap_or_else(|| count(&visit.troubles));
        let growth = growth(*early_size, *late_size);
        writeln!(
            page,
            "| {module} | {reached}/{points}{led_to} | {troubles} | {mean:.3} | {longest:.2} | {slow} | {longest_first:.1} | {growth} | {loading:.0} | {} |",
            cell(missed)
        )?;
    }
    Ok(())
}

/// How much bigger the state got. A visit that soon led to another module has nothing to compare with.
fn growth(early: u32, late: u32) -> String {
    if early == 0 {
        return "-".to_owned();
    }
    format!("{:.0} %", f64::from(late) / f64::from(early) * 100.0 - 100.0)
}

/// The first few names of a list.
fn first(names: &[&str]) -> String {
    names[..names.len().min(3)].join(", ")
}

/// How many kinds of trouble there were, and how often.
fn count(troubles: &[Trouble]) -> String {
    let times: u32 = troubles.iter().map(|trouble| trouble.count).sum();
    if troubles.is_empty() { "none".to_owned() } else { format!("{} kinds, {times} times", troubles.len()) }
}

/// A text that doesn't end a cell of a table.
fn cell(text: &str) -> String {
    text.replace('|', "/").replace(['\r', '\n'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trouble(kind: TroubleKind, what: &str, count: u32) -> Trouble {
        Trouble { kind, what: what.to_owned(), count, module: ResRef::default(), step: 1 }
    }

    fn visit(module: &str, troubles: Vec<Trouble>) -> Visit {
        Visit { module: ResRef::new(module).expect("a short name"), troubles, ..Visit::default() }
    }

    #[test]
    fn a_visit_without_a_beginning_shows_no_growth() {
        assert_eq!((growth(200, 210), growth(200, 190), growth(0, 5000)), ("5 %".into(), "-5 %".into(), "-".into()));
    }

    #[test]
    fn the_page_counts_and_puts_what_is_everywhere_first() {
        let mut results = Results::default();
        let unwritten = |count| trouble(TroubleKind::NoHandler, "ActionJump", count);
        let fault = trouble(TroubleKind::Fault, "script a | b", 9);
        let broken = Visit { error: Some("no\narea".to_owned()), ..visit("four", Vec::new()) };
        let visits =
            vec![visit("one", vec![fault]), visit("two", vec![unwritten(1)]), visit("three", vec![unwritten(2)])];
        results.add_visits(Game::K1, visits);
        results.add_visits(Game::K2, vec![broken, visit("five", Vec::new())]);
        results.add_broken_route("opening", "it is gone");
        assert_eq!((results.modules(), results.routes()), ((1, 5), (0, 1)));

        let page = results.page();
        let place = |text: &str| page.find(text).unwrap_or_else(|| panic!("no \"{text}\" in:\n{page}"));
        place("## Routes: 0 of 1 to the end");
        place("| opening | 0/0 | **fails** it is gone | 0 | none |");
        place("3 of 3 modules go on, 0 without trouble");
        place("1 of 2 modules go on, 1 without trouble");
        place("| four | 0/0 | **no area** |");
        let (everywhere, once) =
            ("| nobody has written `ActionJump` | 2 | 3 | two, three |", "| script a / b | 1 | 9 | one |");
        assert!(place(everywhere) < place(once), "{page}");
    }
}
