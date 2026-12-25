use ke_math::Vec2;

use crate::gff::Struct;

/// The points of an area between which creatures find their way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pth {
    /// The points.
    pub points: Vec<PathPoint>,
}

/// One point.
#[derive(Clone, Debug, PartialEq)]
pub struct PathPoint {
    /// Its place in the area.
    pub position: Vec2,
    /// The points one can walk to from here.
    pub leads_to: Vec<usize>,
}

impl Pth {
    /// Reads the points from the outermost struct of a PTH file (K1 0x00508400). A way to a point that doesn't exist is left
    /// out.
    pub fn read(root: &Struct) -> Self {
        let points = root.list("Path_Points");
        let ways = root.list("Path_Conections");
        let points = points.iter().map(|point| {
            let count = point.u32("Conections").unwrap_or(0) as usize;
            let first = point.u32("First_Conection").unwrap_or(0) as usize;
            let ways = ways.iter().skip(first).take(count);
            let targets = ways.map(|way| way.u32("Destination").unwrap_or(0) as usize);
            PathPoint {
                position: Vec2::new(point.f32("X").unwrap_or(0.0), point.f32("Y").unwrap_or(0.0)),
                leads_to: targets.filter(|target| *target < points.len()).collect(),
            }
        });
        Self { points: points.collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff::Value;

    #[test]
    fn points_and_ways() {
        let point = |x, count, first| {
            let mut point = Struct::new(2);
            point.set("X", Value::F32(x));
            point.set("Y", Value::F32(2.0));
            point.set("Conections", Value::U32(count));
            point.set("First_Conection", Value::U32(first));
            point
        };
        let way = |target| {
            let mut way = Struct::new(3);
            way.set("Destination", Value::U32(target));
            way
        };
        let mut root = Struct::new(u32::MAX);
        root.set("Path_Points", Value::List(vec![point(0.0, 2, 0), point(1.0, 1, 2), point(3.0, u32::MAX, u32::MAX)]));
        root.set("Path_Conections", Value::List(vec![way(1), way(7), way(0)]));
        let path = Pth::read(&root);
        assert_eq!(path.points[1].position, Vec2::new(1.0, 2.0));
        let ways: Vec<_> = path.points.iter().map(|point| point.leads_to.as_slice()).collect();
        assert_eq!(ways, [&[1][..], &[0], &[]], "there is no point 7");
    }
}
