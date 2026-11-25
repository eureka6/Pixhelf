use super::GalleryImage;
use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Geometry {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}
impl Geometry {
    pub fn css(&self) -> String {
        format!(
            "left:{}px;top:{}px;width:{}px;height:{}px",
            self.left, self.top, self.width, self.height
        )
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutItem {
    pub image: GalleryImage,
    pub index: usize,
    pub row: usize,
    pub style: Geometry,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimelineGroup {
    pub date: String,
    pub start: usize,
    pub end: usize,
    pub top: f64,
    pub height: f64,
    pub left: f64,
    pub width: f64,
    pub heading_height: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimelineMonth {
    pub date: String,
    pub top: f64,
    pub height: f64,
    pub left: f64,
    pub width: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GalleryLayout {
    pub items: Vec<LayoutItem>,
    pub groups: Vec<TimelineGroup>,
    pub months: Vec<TimelineMonth>,
    pub height: f64,
    pub row_count: usize,
}

pub fn justified(
    images: &[GalleryImage],
    width: f64,
    gap: f64,
    breaks: &HashSet<usize>,
    boundary_gap: f64,
) -> GalleryLayout {
    let mut layout = GalleryLayout::default();
    if width <= 0.0 || images.is_empty() {
        return layout;
    }
    let target = (width / 2.2).clamp(160.0, 300.0);
    let ratios: Vec<f64> = images
        .iter()
        .map(|image| {
            let r = image.width as f64 / image.height as f64;
            if r.is_finite() && r > 0.0 { r } else { 1.0 }
        })
        .collect();
    let gap_before = |i: usize| {
        if breaks.contains(&i) {
            gap.max(boundary_gap)
        } else {
            gap
        }
    };
    let mut spacing = vec![0.0; images.len()];
    for i in 1..images.len() {
        spacing[i] = spacing[i - 1] + gap_before(i);
    }
    let row_height =
        |start: usize, end: usize, sum: f64| (width - (spacing[end - 1] - spacing[start])) / sum;
    let mut row_start = 0;
    let mut ratio_sum = 0.0;
    let mut section_first_row = 0;
    let mut shared_row_end = 0;
    let add_row = |layout: &mut GalleryLayout,
                   row_start: &mut usize,
                   end: usize,
                   sum: f64,
                   section_end: bool| {
        let fitted = row_height(*row_start, end, sum);
        let height = if section_end && fitted > target * 1.25 {
            target
        } else {
            fitted
        };
        let mut left = 0.0;
        for i in *row_start..end {
            let card_width = height * ratios[i];
            layout.items.push(LayoutItem {
                image: images[i].clone(),
                index: i,
                row: layout.row_count,
                style: Geometry {
                    left,
                    top: layout.height,
                    width: card_width,
                    height,
                },
            });
            left += card_width + gap_before(i + 1);
        }
        layout.height += height
            + if end < images.len() {
                gap_before(end)
            } else {
                0.0
            };
        layout.row_count += 1;
        *row_start = end;
    };
    for index in 0..images.len() {
        if breaks.contains(&index) {
            let mut next_end = index + 1;
            let mut next_sum = ratios[index];
            while next_end < images.len() && !breaks.contains(&next_end) {
                next_sum += ratios[next_end];
                next_end += 1;
            }
            let can_share = index > row_start
                && layout.row_count == section_first_row
                && row_height(row_start, index, ratio_sum) > target * 1.25
                && row_height(row_start, next_end, ratio_sum + next_sum) >= target * 0.85;
            if can_share {
                shared_row_end = next_end
            } else {
                if index > row_start {
                    add_row(&mut layout, &mut row_start, index, ratio_sum, true);
                }
                ratio_sum = 0.0;
            }
            section_first_row = layout.row_count;
        }
        ratio_sum += ratios[index];
        let count = index - row_start + 1;
        let fitted = row_height(row_start, index + 1, ratio_sum);
        if fitted > target || index + 1 < shared_row_end {
            continue;
        }
        if count > 1 && index >= shared_row_end {
            let previous_sum = ratio_sum - ratios[index];
            let previous_height = row_height(row_start, index, previous_sum);
            if previous_height - target < target - fitted {
                add_row(&mut layout, &mut row_start, index, previous_sum, false);
                ratio_sum = ratios[index];
                if width / ratio_sum > target {
                    continue;
                }
            }
        }
        add_row(&mut layout, &mut row_start, index + 1, ratio_sum, false);
        ratio_sum = 0.0;
    }
    if row_start < images.len() {
        add_row(&mut layout, &mut row_start, images.len(), ratio_sum, true)
    }
    layout
}
fn date(image: &GalleryImage) -> &str {
    image.date.as_deref().unwrap_or("unknown")
}
fn month(date: &str) -> &str {
    date.get(..7).unwrap_or(date)
}
pub fn timeline_layout(
    images: &[GalleryImage],
    width: f64,
    gap: f64,
    timeline: bool,
) -> GalleryLayout {
    if !timeline {
        return justified(images, width, gap, &HashSet::new(), gap);
    }
    let mut layout = GalleryLayout::default();
    if width <= 0.0 || images.is_empty() {
        return layout;
    }
    let narrow = width <= 720.0;
    let heading = if narrow { 32.0 } else { 36.0 };
    let month_height = if narrow { 48.0 } else { 52.0 };
    let date_gap = if narrow { 12.0 } else { 16.0 };
    let mut start = 0;
    while start < images.len() {
        let mut end = start + 1;
        while end < images.len() && month(date(&images[end])) == month(date(&images[start])) {
            end += 1
        }
        let breaks: HashSet<usize> = (start + 1..end)
            .filter(|i| date(&images[*i]) != date(&images[*i - 1]))
            .map(|i| i - start)
            .collect();
        let mut section = justified(&images[start..end], width, gap, &breaks, date_gap);
        if start > 0 {
            layout.height += date_gap
        }
        layout.months.push(TimelineMonth {
            date: date(&images[start]).into(),
            top: layout.height,
            height: month_height,
            left: 0.0,
            width,
        });
        layout.height += month_height;
        let mut added = 0.0;
        let mut row_start = 0;
        while row_start < section.items.len() {
            let mut row_end = row_start + 1;
            while row_end < section.items.len()
                && section.items[row_end].row == section.items[row_start].row
            {
                row_end += 1
            }
            let first_date = date(&section.items[row_start].image);
            let last_date = date(&section.items[row_end - 1].image);
            let gap_above = if row_start == 0 {
                0.0
            } else if breaks.contains(&row_start) {
                date_gap
            } else {
                gap
            };
            let day_top = layout.height + section.items[row_start].style.top + added - gap_above;
            if layout.groups.last().map(|g| g.date.as_str()) != Some(first_date)
                || first_date != last_date
            {
                added += heading
            }
            for item in &mut section.items[row_start..row_end] {
                item.index += start;
                item.row += layout.row_count;
                item.style.top += layout.height + added;
                let item_date = date(&item.image);
                if layout.groups.last().map(|g| g.date.as_str()) != Some(item_date) {
                    layout.groups.push(TimelineGroup {
                        date: item_date.into(),
                        start: item.index,
                        end: item.index + 1,
                        top: day_top,
                        left: item.style.left,
                        width: item.style.width,
                        height: 0.0,
                        heading_height: heading + gap_above,
                    });
                } else if let Some(group) = layout.groups.last_mut()
                    && group.top == day_top
                {
                    group.width = item.style.left + item.style.width - group.left;
                }
                if let Some(group) = layout.groups.last_mut() {
                    group.end = item.index + 1;
                    group.height = item.style.top + item.style.height - group.top;
                }
                layout.items.push(item.clone());
            }
            row_start = row_end;
        }
        layout.height += section.height + added;
        layout.row_count += section.row_count;
        start = end;
    }
    layout
}
