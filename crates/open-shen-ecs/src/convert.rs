use open_shen_proto::game::Vector;
use open_shen_types::Vec3;

pub fn to_vector(v: Vec3) -> Vector {
    Vector {
        x: v.x,
        y: v.y,
        z: v.z,
        ..Default::default()
    }
}

pub fn from_vector(v: &Vector) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vec3_round_trips_through_the_protocol_vector() {
        let position = Vec3::new(2747.5, 194.25, -1719.0);
        let vector = to_vector(position);
        assert_eq!((vector.x, vector.y, vector.z), (2747.5, 194.25, -1719.0));
        assert_eq!(from_vector(&vector), position);
    }
}
