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

#[derive(Reflect)]
struct Cache { //~ nothing of this type is stored; mark the fields that hold it `#[reflect(rebuilt)]` instead
    #[reflect(rebuilt)]
    count: u32,
}

fn main() {}
