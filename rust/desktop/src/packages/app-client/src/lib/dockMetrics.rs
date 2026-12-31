pub fn create_dock_metrics_publisher<S>(mut sink: S) -> impl FnMut(Option<f64>)
where
    S: FnMut(f64),
{
    let mut published_height: Option<f64> = None;
    move |dock| {
        let height = dock.unwrap_or(0.0);
        if published_height != Some(height) {
            published_height = Some(height);
            sink(height);
        }
    }
}

pub fn publish_dock_height_px(px: f64) -> f64 {
    px
}

#[cfg(test)]
mod tests {
    use super::create_dock_metrics_publisher;

    #[core::prelude::v1::test]
    fn publishes_height_only_when_changed() {
        let mut seen = Vec::new();
        let mut publish = create_dock_metrics_publisher(|height| seen.push(height));
        publish(None);
        publish(Some(0.0));
        publish(Some(52.0));
        publish(Some(52.0));
        publish(Some(48.0));
        drop(publish);
        assert_eq!(seen, vec![0.0, 52.0, 48.0]);
    }
}