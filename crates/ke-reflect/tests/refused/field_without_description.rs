use std::collections::HashMap;

use ke_reflect::Reflect;

struct Handle;

#[derive(Reflect)]
struct Creature {
    hit_points: i32,
    model: Handle, //~ `Handle` has no description, so files and tools can't hold it
    names: HashMap<u32, String>, //~ `HashMap<u32, String>` has no description
    count: usize, //~ `usize` has no description
}

#[derive(Reflect)]
enum Order {
    Follow(Handle), //~ `Handle` has no description
}

fn main() {}
