#[derive(Clone, Copy, Default)]
pub struct Buttons {
    pub left: bool,
    pub right: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    None,
    Slice,
    Rotate,
    Pan,
}
impl Buttons {
    pub fn motion(self, cutaway: bool, slice_tool: bool, shift: bool) -> Motion {
        if !self.left && !self.right {
            Motion::None
        } else if (self.left && self.right) || shift {
            Motion::Pan
        } else if self.right {
            if cutaway { Motion::Rotate } else { Motion::Pan }
        } else if cutaway && slice_tool {
            Motion::Slice
        } else {
            Motion::Rotate
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn right_rotates_and_both_pan_in_either_press_order() {
        for right_first in [false, true] {
            let mut buttons = Buttons {
                left: !right_first,
                right: right_first,
            };
            assert_eq!(
                buttons.motion(true, true, false),
                if right_first {
                    Motion::Rotate
                } else {
                    Motion::Slice
                }
            );
            buttons.left = true;
            buttons.right = true;
            assert_eq!(buttons.motion(true, true, false), Motion::Pan);
            buttons.left = false;
            assert_eq!(buttons.motion(true, true, false), Motion::Rotate);
            buttons.right = false;
            assert_eq!(buttons.motion(true, true, false), Motion::None);
        }
        assert_eq!(
            Buttons {
                left: true,
                right: true
            }
            .motion(true, true, false),
            Motion::Pan
        );
        assert_eq!(
            Buttons {
                left: true,
                right: false
            }
            .motion(true, true, true),
            Motion::Pan
        );
        assert_eq!(
            Buttons {
                left: false,
                right: true
            }
            .motion(false, false, false),
            Motion::Pan
        );
    }
}
