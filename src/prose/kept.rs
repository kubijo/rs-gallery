//! What prose keeps from frame to frame: its trees, fences, formulas and pictures.

use std::sync::Arc;

use markdown::mdast;

use super::math::Typeset;

/// What prose keeps from frame to frame, in the context it is drawn in.
///
/// Each shelf holds up to a weight, and past it `quick_cache` chooses what goes,
/// keeping what has been used again over what has not.
/// egui's `FrameCache` gives up whatever one frame did not use:
/// a scene come back to would be parsed, highlighted and typeset again.
pub(super) struct Kept {
    /// Trees by their text, weighing its length.
    pub(super) trees: Shelf<Option<Arc<mdast::Root>>>,
    /// Fences laid out in their colours, by language,
    /// text and size, weighing the text's length.
    pub(super) fences: Shelf<Arc<egui::text::LayoutJob>>,
    /// Formulas typeset, by source, style and ink,
    /// weighing their drawing's length.
    pub(super) formulas: Shelf<Result<Arc<Typeset>, String>>,
    /// Formulas drawn at a size in pixels, weighing
    /// their bytes. One given up frees its texture.
    pub(super) pictures: Shelf<egui::TextureHandle>,
}

/// One cache behind one lock. `quick_cache`'s shared cache splits its weight among shards,
/// a number of them that goes by the machine's cores, and holds nothing heavier than one.
pub(super) struct Shelf<V>(
    egui::mutex::Mutex<quick_cache::unsync::Cache<u64, Weighed<V>, ItsWeight>>,
);

#[cfg(test)]
impl<V> Shelf<V> {
    pub(super) fn len(&self) -> usize {
        self.0.lock().len()
    }

    fn weight(&self) -> u64 {
        self.0.lock().weight()
    }
}

#[derive(Clone)]
pub(super) struct Weighed<V> {
    kept: V,
    weight: u64,
}

#[derive(Clone)]
pub(super) struct ItsWeight;

impl<V> quick_cache::Weighter<u64, Weighed<V>> for ItsWeight {
    fn weight(&self, _: &u64, weighed: &Weighed<V>) -> u64 {
        weighed.weight
    }
}

const TEXT_SHELF: u64 = 4 << 20;
const PICTURE_SHELF: u64 = 64 << 20;

impl Kept {
    pub(super) fn of(ctx: &egui::Context) -> Arc<Self> {
        ctx.data_mut(|data| {
            let kept =
                data.get_temp_mut_or_insert_with(egui::Id::new("gallery-prose-kept"), || {
                    Arc::new(Self {
                        trees: shelf(TEXT_SHELF),
                        fences: shelf(TEXT_SHELF),
                        formulas: shelf(TEXT_SHELF),
                        pictures: shelf(PICTURE_SHELF),
                    })
                });
            kept.clone()
        })
    }
}

/// A shelf that holds up to `weight`.
fn shelf<V>(weight: u64) -> Shelf<V> {
    let cache = quick_cache::unsync::Cache::with_weighter(256, weight, ItsWeight);
    Shelf(egui::mutex::Mutex::new(cache))
}

/// What `shelf` holds under `key`, made and weighed by `make`
/// when it holds nothing. What weighs more than the shelf
/// holds is made each time.
pub(super) fn kept<V: Clone>(shelf: &Shelf<V>, key: u64, make: impl FnOnce() -> (V, usize)) -> V {
    if let Some(found) = shelf.0.lock().get(&key) {
        return found.kept.clone();
    }
    // Made with the shelf unlocked: a picture is drawn and handed to the context here.
    let (kept, weight) = make();
    let weighed = Weighed {
        kept: kept.clone(),
        weight: u64::try_from(weight).unwrap_or(u64::MAX).max(1),
    };
    shelf.0.lock().insert(key, weighed);
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prose::{set_scale, testing::drawn};

    #[test]
    fn a_step_of_the_scale_draws_a_formula_again_without_typesetting_it_again() {
        let mut harness = drawn(r"$$a^2 + b^2$$");
        let shelf = Kept::of(&harness.ctx);
        assert_eq!((shelf.formulas.len(), shelf.pictures.len()), (1, 1));
        set_scale(&harness.ctx, 1.5);
        harness.run_steps(2);
        assert_eq!(
            (shelf.formulas.len(), shelf.pictures.len()),
            (1, 2),
            "typeset once, drawn at each size"
        );
    }

    #[test]
    fn a_shelf_holds_no_more_than_its_weight_and_a_picture_given_up_frees_its_texture() {
        let ctx = egui::Context::default();
        let shelf: Shelf<egui::TextureHandle> = shelf(1_000);
        let textures = || ctx.tex_manager().read().num_allocated();
        let before = textures();
        for key in 0..50 {
            drop(kept(&shelf, key, || {
                let image = egui::ColorImage::filled([1, 1], egui::Color32::WHITE);
                let texture = ctx.load_texture("kept", image, egui::TextureOptions::LINEAR);
                (texture, 100)
            }));
        }
        assert!(
            shelf.weight() <= 1_000 && shelf.len() <= 10,
            "no more than it holds: {} in {}",
            shelf.weight(),
            shelf.len()
        );
        assert!(
            shelf.len() >= 5,
            "and most of what it has room for: {}",
            shelf.len()
        );
        assert_eq!(
            textures() - before,
            shelf.len(),
            "a texture for each picture kept and none for one given up"
        );
    }
}
