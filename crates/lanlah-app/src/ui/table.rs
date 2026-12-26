//! Rows and columns of text. The first row is the head, and it stands on the line.

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Renderer as _, Shell, mouse, renderer};
use iced::{Color, Event, Length, Point, Rectangle, Size, Theme};

use super::markup::Align;
use super::wire::THIN;
use super::{Element, Ui};
use crate::render::Renderer;

/// Room between two columns.
const GAP: f32 = 24.0;
/// Room above and below the text of a cell.
const REST: f32 = 7.0;
/// Height of a row in which nothing has been written yet.
const LINE: f32 = 23.0;

/// Rows and columns.
pub(crate) struct Table<'a, Message> {
    /// Row by row.
    cells: Vec<Element<'a, Message>>,
    aligns: Vec<Align>,
    is_rtl: bool,
    line: Color,
    faint: Color,
}

impl<'a, Message> Table<'a, Message> {
    /// Puts `cells` into as many columns as there are in `aligns`, row by row.
    pub(crate) fn new(
        ui: &Ui,
        cells: Vec<Element<'a, Message>>,
        aligns: Vec<Align>,
        is_rtl: bool,
    ) -> Self {
        Self {
            cells,
            aligns,
            is_rtl,
            line: ui.colors.line,
            faint: ui.colors.faint,
        }
    }

    fn columns(&self) -> usize {
        self.aligns.len().max(1)
    }
}

/// Shares some room between columns that would like to have more. Narrow ones get all they
/// need, the others get the same.
fn share(wishes: &[f32], room: f32) -> Vec<f32> {
    let mut widths = wishes.to_vec();
    if wishes.iter().sum::<f32>() <= room {
        return widths;
    }
    let mut order: Vec<usize> = (0..wishes.len()).collect();
    order.sort_by(|a, b| wishes[*a].total_cmp(&wishes[*b]));
    let mut left = room.max(0.0);
    for (done, column) in order.iter().enumerate() {
        let fair = left / (order.len() - done) as f32;
        widths[*column] = wishes[*column].min(fair);
        left -= widths[*column];
    }
    widths
}

impl<Message> Widget<Message, Theme, Renderer> for Table<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.cells.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.cells);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let columns = self.columns();
        let mut arrange = |index: usize, cell: &mut Element<'_, Message>, width: f32| {
            let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
            cell.as_widget_mut()
                .layout(&mut tree.children[index], renderer, &limits)
        };
        let mut wishes = vec![0.0_f32; columns];
        for (index, cell) in self.cells.iter_mut().enumerate() {
            let width = arrange(index, cell, f32::INFINITY).size().width.ceil();
            wishes[index % columns] = wishes[index % columns].max(width);
        }
        let gaps = GAP * (columns - 1) as f32;
        let widths = share(&wishes, limits.max().width - gaps);
        let whole = widths.iter().sum::<f32>() + gaps;

        let mut nodes = Vec::with_capacity(self.cells.len());
        let mut top = 0.0;
        for (row, cells) in self.cells.chunks_mut(columns).enumerate() {
            let arranged = cells.iter_mut().enumerate().map(|(column, cell)| {
                arrange(row * columns + column, cell, widths[column].max(1.0))
            });
            let arranged: Vec<Node> = arranged.collect();
            let height = arranged.iter().map(|node| node.size().height);
            let height = height.fold(LINE, f32::max) + 2.0 * REST;
            let mut start = 0.0;
            for (column, node) in arranged.into_iter().enumerate() {
                let slack = widths[column] - node.size().width;
                let shift = match self.aligns.get(column) {
                    Some(Align::Middle) => slack / 2.0,
                    Some(Align::End) => slack,
                    _ => 0.0,
                };
                let x = start + shift.max(0.0);
                let x = if self.is_rtl {
                    whole - x - node.size().width
                } else {
                    x
                };
                nodes.push(node.move_to(Point::new(x.round(), top + REST)));
                start += widths[column] + GAP;
            }
            top += height;
        }
        Node::with_children(Size::new(whole, top), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let children = tree.children.iter_mut().zip(layout.children());
        for (cell, (tree, layout)) in self.cells.iter_mut().zip(children) {
            cell.as_widget_mut()
                .operate(tree, layout, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let children = tree.children.iter_mut().zip(layout.children());
        for (cell, (tree, layout)) in self.cells.iter_mut().zip(children) {
            cell.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let children = tree.children.iter().zip(layout.children());
        let interactions = self.cells.iter().zip(children);
        interactions
            .map(|(cell, (tree, layout))| {
                cell.as_widget()
                    .mouse_interaction(tree, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let cells: Vec<Layout<'_>> = layout.children().collect();
        for (row, cells) in cells.chunks(self.columns()).enumerate().skip(1) {
            let top = cells.iter().map(|cell| cell.bounds().y);
            let top = top.fold(f32::INFINITY, f32::min) - REST;
            let (height, color) = if row == 1 {
                (THIN, self.line)
            } else {
                (1.0, self.faint)
            };
            let rule = renderer::Quad {
                bounds: Rectangle {
                    y: (top - height / 2.0).round(),
                    height,
                    ..bounds
                },
                ..renderer::Quad::default()
            };
            if rule.bounds.intersects(viewport) {
                renderer.fill_quad(rule, color);
            }
        }
        for (cell, (tree, layout)) in self.cells.iter().zip(tree.children.iter().zip(cells)) {
            if layout.bounds().intersects(viewport) {
                cell.as_widget()
                    .draw(tree, renderer, theme, style, layout, cursor, viewport);
            }
        }
    }
}

impl<'a, Message: 'a> From<Table<'a, Message>> for Element<'a, Message> {
    fn from(table: Table<'a, Message>) -> Self {
        Self::new(table)
    }
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn narrow_columns_get_what_they_need() {
        assert_eq!(share(&[10.0, 20.0], 100.0), [10.0, 20.0]);
        assert_eq!(share(&[500.0, 20.0, 300.0], 220.0), [100.0, 20.0, 100.0]);
        assert_eq!(share(&[500.0, 90.0, 300.0], 210.0), [70.0, 70.0, 70.0]);
        assert_eq!(share(&[5.0], 0.0), [0.0]);
        assert_eq!(share(&[], 10.0), [0.0; 0]);
    }
}
