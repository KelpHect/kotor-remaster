use ke_reflect::{Reflect, commands};

struct Shelf;

#[commands]
impl Shelf {
    fn look(&self) {} //~ `look` needs a documentation comment, by which it is found
}

#[commands]
impl Shelf {
    /// Makes a shelf.
    fn new() -> Self { //~ `new` needs `&self` for a query or `&mut self` for a command that changes something
        Self
    }
}

#[commands]
impl Shelf {
    const PLACES: usize = 9; //~ only functions can be commands; put the rest into another block
}

#[commands]
impl Shelf {
    /// Puts something there.
    fn put(&mut self, _item: std::fs::File) {} //~ `File` has no description
}

struct Drawer;

#[commands]
impl Drawer {
    /// Gives something.
    fn take(&mut self) -> std::fs::File { //~ `File` has no description
        unimplemented!()
    }
}

#[commands]
impl Clone for Shelf { //~ `commands` goes over the functions of a type, not of a trait
    /// Gives another one.
    fn clone(&self) -> Self {
        Self
    }
}

#[commands] //~ `commands` goes over an `impl` block
#[derive(Reflect)]
struct Table(u8);

fn main() {}
