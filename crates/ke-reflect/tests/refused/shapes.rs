use ke_reflect::Reflect;

#[derive(Reflect)]
enum Never {} //~ an enum without variants has no values

#[derive(Reflect)]
union Bits { //~ only a struct or an enum can derive `Reflect`
    float: f32,
    whole: u32,
}

#[derive(Reflect)]
struct Pair<T>(T, T); //~ a type with parameters can't derive `Reflect`

fn main() {}
