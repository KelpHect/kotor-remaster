use ke_reflect::Reflect;

#[derive(Reflect)]
struct Named {
    #[reflect(range = 0..=5)]
    name: String, //~ a unit or a range needs a field with numbers
}

fn main() {
    Named::describe();
}
