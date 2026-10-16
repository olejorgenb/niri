//! Placing a new tiled window by its `open-column` rule.

use niri_config::{ColumnInsertionPosition, OpenColumn};

use super::{ColumnWidth, ScrollingSpace};
use crate::layout::tile::Tile;
use crate::layout::LayoutElement;

impl<W: LayoutElement> ScrollingSpace<W> {
    /// Adds a new tile where its `open-column` rule says.
    ///
    /// Without the rule, or with `right`, this is `add_tile(None, ..)`: a new column to the right
    /// of the focused one. A window doesn't join the focused column if that column, or the window
    /// itself, is pending fullscreen or maximized; it opens in a new column to the right instead.
    pub fn add_tile_by_open_column(
        &mut self,
        tile: Tile<W>,
        activate: bool,
        width: ColumnWidth,
        is_full_width: bool,
    ) {
        let rules = tile.window().rules();
        let open_column = rules.open_column;
        let position = rules
            .column_insertion_position
            .unwrap_or(ColumnInsertionPosition::Bottom);

        if self.columns.is_empty() {
            self.add_tile(None, tile, activate, width, is_full_width, None);
            return;
        }

        let col_idx = self.active_column_idx;
        match open_column {
            None | Some(OpenColumn::Right) => {
                self.add_tile(None, tile, activate, width, is_full_width, None);
            }
            Some(OpenColumn::Left) => {
                self.add_tile(Some(col_idx), tile, activate, width, is_full_width, None);
            }
            Some(OpenColumn::Focused) => {
                if !self.columns[col_idx].pending_sizing_mode().is_normal()
                    || !tile.window().pending_sizing_mode().is_normal()
                {
                    self.add_tile(None, tile, activate, width, is_full_width, None);
                    return;
                }

                let tile_idx = match position {
                    ColumnInsertionPosition::Top => Some(0),
                    ColumnInsertionPosition::Bottom => None,
                };
                self.add_tile_to_column(col_idx, tile_idx, tile, activate);
            }
        }
    }
}
