//! What `#[commands]` makes of an `impl` block.

use ke_reflect::json::{self, Json};
use ke_reflect::{Call, CommandError, Commands, Deadline, Reflect, commands};

/// Things with a place for each.
struct Shelf {
    items: Vec<String>,
}

/// What stands on a shelf.
#[derive(Debug, PartialEq, Reflect)]
struct Items {
    items: Vec<String>,
}

#[commands]
impl Shelf {
    /// Puts something on the shelf.
    ///
    /// It goes to the end unless a place is given.
    pub fn put(
        &mut self,
        /// What to put there.
        item: String,
        #[reflect(range = 0..=9, unit = "places", default)] place: Option<u32>,
    ) -> Result<Items, CommandError> {
        let place = place.map_or(self.items.len(), |place| place as usize);
        if place > self.items.len() {
            return Err(format!("the shelf has {} items", self.items.len()).into());
        }
        self.items.insert(place, item);
        Ok(self.look())
    }

    /// Says what stands there.
    fn look(&self) -> Items {
        Items { items: self.items.clone() }
    }

    /// Takes everything away.
    fn r#move(&mut self) {
        self.items.clear();
    }

    /// Adds dust until the time is over.
    pub(crate) fn wait(&mut self, deadline: Deadline, r#type: String) -> Result<(), CommandError> {
        while !deadline.is_over() {
            std::thread::yield_now();
        }
        self.items.push(r#type);
        Ok(())
    }
}

fn call(shelf: &mut Shelf, name: &str, arguments: &str) -> Result<String, CommandError> {
    let command = Shelf::commands().into_iter().find(|command| command.name == name).expect(name);
    let arguments = Json::parse(arguments).expect("valid JSON");
    let call = Call { arguments: &arguments, deadline: Deadline::after_seconds(0.01) };
    (command.run)(shelf, &call).map(|answer| answer.to_string())
}

#[test]
fn every_function_is_a_command_with_its_description() {
    let commands = Shelf::commands();
    let names: Vec<_> = commands.iter().map(|command| (command.name, command.changes)).collect();
    assert_eq!(names, [("put", true), ("look", false), ("move", true), ("wait", true)]);
    assert_eq!(commands[0].docs, "Puts something on the shelf.\n\nIt goes to the end unless a place is given.");
    let expected = r#"{"title": "PutArguments", "type": "object", "properties": {"item": {"description": "What to put there.", "type": "string"}, "place": {"anyOf": [{"type": "integer", "minimum": 0, "maximum": 9, "x-unit": "places"}, {"type": "null"}], "default": null}}, "required": ["item"], "additionalProperties": false}"#;
    assert_eq!(json::schema((commands[0].arguments)()), expected);
    assert_eq!((commands[0].answer)().name, "Items");
    assert!(!json::schema((commands[3].arguments)()).contains("deadline"), "callers don't give it as an argument");
}

#[test]
fn a_call_runs_the_function() {
    let mut shelf = Shelf { items: Vec::new() };
    assert_eq!(call(&mut shelf, "put", r#"{"item": "book"}"#).as_deref(), Ok(r#"{"items": ["book"]}"#));
    assert_eq!(
        call(&mut shelf, "put", r#"{"item": "cup", "place": 0}"#).as_deref(),
        Ok(r#"{"items": ["cup", "book"]}"#)
    );
    assert_eq!(call(&mut shelf, "wait", r#"{"type": "dust"}"#).as_deref(), Ok("{}"));
    assert_eq!(call(&mut shelf, "look", "{}").as_deref(), Ok(r#"{"items": ["cup", "book", "dust"]}"#));
    assert_eq!(call(&mut shelf, "move", "{}").as_deref(), Ok("{}"));
    assert_eq!(shelf.items, [""; 0]);
}

#[test]
fn wrong_arguments_never_reach_the_function() {
    let mut shelf = Shelf { items: Vec::new() };
    let mut refused = |name: &str, arguments: &str| match call(&mut shelf, name, arguments) {
        Err(CommandError::Arguments(error)) => error.to_string(),
        other => panic!("{name} {arguments}: {other:?}"),
    };
    assert_eq!(refused("put", "{}"), "line 1: the field `item` is missing and has no default");
    assert_eq!(
        refused("put", r#"{"item": "cup", "place": 10}"#),
        "line 1: place: 10 isn't allowed; allowed are whole numbers, 0 to 9 places"
    );
    assert_eq!(refused("look", r#"{"at": "it"}"#), "line 1: there is no field `at`; there are none");
    assert_eq!(refused("look", "[]"), "line 1: named fields in curly brackets expected, a list found");
    let error = call(&mut shelf, "put", r#"{"item": "cup", "place": 2}"#);
    assert_eq!(error, Err(CommandError::Refused("the shelf has 0 items".to_owned())));
}

/// A block may have parameters of its own.
struct Desk<'a, T> {
    drawer: &'a mut T,
}

#[commands]
impl<'a, T: Copy + Into<f64>> Desk<'a, T> {
    /// Says what lies in the drawer.
    fn open(&self) -> Drawer {
        Drawer { value: (*self.drawer).into() }
    }
}

#[derive(Reflect)]
struct Drawer {
    value: f64,
}

#[test]
fn a_type_with_parameters_can_have_commands() {
    let mut number = 5_u8;
    let mut desk = Desk { drawer: &mut number };
    let arguments = Json::parse("{}").expect("valid JSON");
    let call = Call { arguments: &arguments, deadline: Deadline::after_seconds(1.0) };
    let answer = (Desk::<u8>::commands()[0].run)(&mut desk, &call).expect("no arguments to get wrong");
    assert_eq!(answer.to_string(), r#"{"value": 5.0}"#);
}
