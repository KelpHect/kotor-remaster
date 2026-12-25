use ke_reflect::Reflect;

struct Handle;

#[derive(Reflect)]
struct Creature {
    #[reflect(rebuilt)]
    model: Handle, //~ `Handle: Default` is not satisfied
}

fn main() {}
