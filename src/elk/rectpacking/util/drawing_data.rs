//! `DrawingData`: the metrics of a drawing.

use super::drawing_data_descriptor::DrawingDataDescriptor;
use super::drawing_util::compute_scale_measure;

/// `DrawingData`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawingData {
    scale_measure: f64,
    drawing_width: f64,
    drawing_height: f64,
    area: f64,
    aspect_ratio: f64,
    /// The desired aspect ratio.
    dar: f64,
    placement_option: DrawingDataDescriptor,
    next_xcoordinate: f64,
    next_ycoordinate: f64,
}

impl DrawingData {
    /// `new DrawingData(dar, drawingWidth, drawingHeight, placementOption)`.
    pub fn new(
        dar: f64,
        drawing_width: f64,
        drawing_height: f64,
        placement_option: DrawingDataDescriptor,
    ) -> Self {
        Self::with_next(
            dar,
            drawing_width,
            drawing_height,
            placement_option,
            0.0,
            0.0,
        )
    }

    /// `new DrawingData(dar, drawingWidth, drawingHeight, placementOption,
    /// nextXcoord, nextYcoord)`.
    pub fn with_next(
        dar: f64,
        drawing_width: f64,
        drawing_height: f64,
        placement_option: DrawingDataDescriptor,
        next_xcoord: f64,
        next_ycoord: f64,
    ) -> Self {
        let mut d = DrawingData {
            scale_measure: 0.0,
            drawing_width,
            drawing_height,
            area: 0.0,
            aspect_ratio: 0.0,
            dar,
            placement_option,
            next_xcoordinate: next_xcoord,
            next_ycoordinate: next_ycoord,
        };
        d.calc_area_aspect_ratio_scale_measure();
        d
    }

    /// `calcAreaAspectRatioScaleMeasure()`.
    fn calc_area_aspect_ratio_scale_measure(&mut self) {
        if self.drawing_width > 0.0 && self.drawing_height > 0.0 {
            self.area = self.drawing_width * self.drawing_height;
            self.aspect_ratio = self.drawing_width / self.drawing_height;
            self.scale_measure =
                compute_scale_measure(self.drawing_width, self.drawing_height, self.dar);
        }
    }

    pub fn get_drawing_width(&self) -> f64 {
        self.drawing_width
    }

    pub fn set_drawing_width(&mut self, drawing_width: f64) {
        self.drawing_width = drawing_width;
        self.calc_area_aspect_ratio_scale_measure();
    }

    pub fn get_drawing_height(&self) -> f64 {
        self.drawing_height
    }

    pub fn set_drawing_height(&mut self, drawing_height: f64) {
        self.drawing_height = drawing_height;
        self.calc_area_aspect_ratio_scale_measure();
    }

    pub fn get_scale_measure(&self) -> f64 {
        self.scale_measure
    }

    pub fn get_area(&self) -> f64 {
        self.area
    }

    pub fn get_aspect_ratio(&self) -> f64 {
        self.aspect_ratio
    }

    pub fn get_placement_option(&self) -> DrawingDataDescriptor {
        self.placement_option
    }

    pub fn set_placement_option(&mut self, placement_option: DrawingDataDescriptor) {
        self.placement_option = placement_option;
    }

    pub fn get_next_xcoordinate(&self) -> f64 {
        self.next_xcoordinate
    }

    pub fn get_next_ycoordinate(&self) -> f64 {
        self.next_ycoordinate
    }

    pub fn get_desired_aspect_ratio(&self) -> f64 {
        self.dar
    }
}
