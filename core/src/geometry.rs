//! Geometría básica: rectángulos y lados de anclaje de las flechas.

use crate::canvas::Side;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn cx(&self) -> f64 {
        self.x + self.w / 2.0
    }

    pub fn cy(&self) -> f64 {
        self.y + self.h / 2.0
    }

    /// ¿Se tocan, dejando al menos `gap` de separación?
    pub fn intersects(&self, o: &Rect, gap: f64) -> bool {
        self.x < o.right() + gap
            && o.x < self.right() + gap
            && self.y < o.bottom() + gap
            && o.y < self.bottom() + gap
    }
}

/// Elige de qué lado sale y a qué lado llega una flecha de `a` a `b`.
///
/// Prefiere conexiones horizontales (las ideas suelen fluir de izquierda a
/// derecha) salvo que una tarjeta esté claramente encima o debajo de la otra.
pub fn best_sides(a: Rect, b: Rect) -> (Side, Side) {
    let dx = b.cx() - a.cx();
    let dy = b.cy() - a.cy();
    let gap_x = (b.x - a.right()).max(a.x - b.right());
    let gap_y = (b.y - a.bottom()).max(a.y - b.bottom());

    let horizontal = if gap_x > 0.0 && gap_y <= 0.0 {
        true
    } else if gap_y > 0.0 && gap_x <= 0.0 {
        false
    } else if gap_x > 0.0 && gap_y > 0.0 {
        dx.abs() >= dy.abs() * 0.6
    } else {
        dx.abs() >= dy.abs()
    };

    if horizontal {
        if dx >= 0.0 {
            (Side::Right, Side::Left)
        } else {
            (Side::Left, Side::Right)
        }
    } else if dy >= 0.0 {
        (Side::Bottom, Side::Top)
    } else {
        (Side::Top, Side::Bottom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f64 = 260.0;
    const H: f64 = 60.0;

    #[test]
    fn neighbours_connect_by_facing_sides() {
        let a = Rect::new(0.0, 0.0, W, H);
        assert_eq!(best_sides(a, Rect::new(400.0, 0.0, W, H)), (Side::Right, Side::Left));
        assert_eq!(best_sides(a, Rect::new(-400.0, 10.0, W, H)), (Side::Left, Side::Right));
        assert_eq!(best_sides(a, Rect::new(20.0, 200.0, W, H)), (Side::Bottom, Side::Top));
        assert_eq!(best_sides(a, Rect::new(0.0, -200.0, W, H)), (Side::Top, Side::Bottom));
    }

    #[test]
    fn mind_map_children_stay_horizontal() {
        let parent = Rect::new(0.0, 0.0, W, H);
        let far_child = Rect::new(W + 80.0, 300.0, W, H);
        assert_eq!(best_sides(parent, far_child), (Side::Right, Side::Left));
    }

    #[test]
    fn intersects_respects_gap() {
        let a = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert!(!a.intersects(&Rect::new(110.0, 0.0, 10.0, 10.0), 0.0));
        assert!(a.intersects(&Rect::new(110.0, 0.0, 10.0, 10.0), 20.0));
    }
}
