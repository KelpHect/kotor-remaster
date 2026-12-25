use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

use ke_formats::{Game, ResRef};

use crate::player::Player;
use crate::troubles::{Trouble, TroubleKind};
use crate::visit::Visit;

/// How far both games can be played, as a page to read: the routes, then the modules, then everything that went wrong.
#[derive(Debug, Default)]
pub struct Results {
    routes: Vec<RouteResult>,
    visits: Vec<(Game, Vec<Visit>)>,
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
            };
            writeln!(page, "| {what} | {} | {count} | {} |", places.len(), places[..places.len().min(3)].join(", "))?;
        }
        Ok(())
    }
}

fn write_visits(page: &mut String, game: Game, visits: &[Visit]) -> fmt::Result {
    let opened = visits.iter().filter(|visit| visit.error.is_none()).count();
    let quiet = visits.iter().filter(|visit| visit.error.is_none() && visit.troubles.is_empty()).count();
    let slow: Vec<ResRef> = visits.iter().filter(|visit| visit.slow > 0).map(|visit| visit.module).collect();
    writeln!(page, "\n## {game}: {opened} of {} modules go on, {quiet} without trouble\n", visits.len())?;
    writeln!(page, "{} modules have steps longer than a millisecond.\n", slow.len())?;
    writeln!(
        page,
        "| module | objects | troubles | step, ms | longest | slow | the first time | grows by | loads in, ms |"
    )?;
    writeln!(page, "|---|---|---|---|---|---|---|---|---|")?;
    for visit in visits {
        let Visit { module, objects, mean, longest, slow, longest_first, early_size, late_size, loading, .. } = visit;
        let troubles = visit.error.as_ref().map(|error| format!("**{}**", cell(error)));
        let troubles = troubles.unwrap_or_else(|| count(&visit.troubles));
        let growth = f64::from(*late_size) / f64::from((*early_size).max(1)) * 100.0 - 100.0;
        writeln!(
            page,
            "| {module} | {objects} | {troubles} | {mean:.3} | {longest:.2} | {slow} | {longest_first:.1} | {growth:.0} % | {loading:.0} |"
        )?;
    }
    Ok(())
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
        place("| four | 0 | **no area** |");
        let (everywhere, once) =
            ("| nobody has written `ActionJump` | 2 | 3 | two, three |", "| script a / b | 1 | 9 | one |");
        assert!(place(everywhere) < place(once), "{page}");
    }
}
