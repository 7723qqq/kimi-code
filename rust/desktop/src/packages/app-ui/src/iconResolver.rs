pub const SIZE_SM: f64 = 14.0;
pub const SIZE_MD: f64 = 16.0;
pub const SIZE_LG: f64 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconSize {
    Sm,
    Md,
    Lg,
}

impl IconSize {
    pub fn px(self) -> f64 {
        match self {
            Self::Sm => SIZE_SM,
            Self::Md => SIZE_MD,
            Self::Lg => SIZE_LG,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_icon_sizes_to_pixel_values() {
        assert_eq!(IconSize::Sm.px(), SIZE_SM);
        assert_eq!(IconSize::Md.px(), SIZE_MD);
        assert_eq!(IconSize::Lg.px(), SIZE_LG);
        assert_eq!((SIZE_SM, SIZE_MD, SIZE_LG), (14.0, 16.0, 20.0));
    }
}