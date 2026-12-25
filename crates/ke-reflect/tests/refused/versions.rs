use ke_reflect::Reflect;

#[derive(Reflect)]
#[reflect(version = 2)]
struct NoWayBack { //~ version 2 needs a way to read older files
    count: u8,
}

#[derive(Reflect)]
#[reflect(version = 2)]
struct FromTheFuture { //~ something is new since version 3, but the type has version 2
    #[reflect(since = 3)]
    count: u8,
}

#[derive(Reflect)]
#[reflect(version = 2)]
enum NewInTheMiddle { //~ new variants go to the end
    Old,
    #[reflect(since = 2)]
    New,
    Older,
}

fn main() {}
