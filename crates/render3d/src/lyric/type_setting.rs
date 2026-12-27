//! 把一句原文和译文排好,栅格成一张浓度图。粒子的落点与最后的
//! 实字都取自这一张(docs/adr/0047)。

use std::ops::Range;
use std::sync::Arc;

use parley::fontique::{
    Blob, Collection, CollectionOptions, SourceCache,
};
use parley::{
    Alignment, AlignmentOptions, FontContext,
    FontFamilyName, FontWeight, GenericFamily, GlyphRun,
    Language, Layout, LayoutContext, LineHeight,
    PositionedLayoutItem, StyleProperty,
};
use swash::FontRef;
use swash::scale::image::Image;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::Vector;

/// 一行占字号的几倍高。
const LEADING: f32 = 1.3;
/// 字外面留的边、原文与译文之间的空,都按原文字号算。
const PADDING: f32 = 0.15;
const GAP: f32 = 0.2;
/// 放不下时每次至少缩这么多,保证缩得完。
const SHRINK: f32 = 0.96;
/// 缩到这么小(像素)还放不下就算了。
const SMALLEST: f32 = 1.0;
/// 折行折匀时二分几次:窗口再宽也精确到几个像素。
const HALVINGS: usize = 9;
/// 系统只有常规体时描粗的量,按字号算。每条笔画加粗它的
/// 两倍,与 Slint 用的 Skia 一致。
const EMBOLDEN: f32 = 1.0 / 64.0;

const WORDS: Voice = Voice {
    channel: 0,
    weight: 700.0,
    rows: 2,
};
const GLOSS: Voice = Voice {
    channel: 1,
    weight: 600.0,
    rows: 2,
};

/// 原文或译文各自的排法。
#[derive(Clone, Copy)]
struct Voice {
    channel: usize,
    weight: f32,
    rows: usize,
}

/// 都是物理像素。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TypeSpec {
    /// 一行最宽多少。
    pub width_px: f32,
    pub size_px: f32,
    pub gloss_px: f32,
}

/// 排好的一句。图正好包住字,左右居中,宽高至少是 1。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Setting {
    pub width: u32,
    pub height: u32,
    /// RG8,逐行紧排:R 原文、G 译文。
    pub mask: Vec<u8>,
    /// 原文第一行的中线,像素。
    pub first_line_y: f32,
}

/// 整个播放页共用一个:系统字体在新建时找一遍,不便宜。
pub(crate) struct Typesetter {
    fonts: FontContext,
    layouts: LayoutContext<()>,
    scaler: ScaleContext,
    glyph: Image,
    /// 内嵌字体的家族名。
    embedded: Vec<String>,
}

impl Typesetter {
    /// 只用系统字体。
    pub(crate) fn new() -> Self {
        Self::over(true)
    }

    /// 先用内嵌的这几份字体,缺字再找系统的。
    pub(crate) fn with_fonts(
        fonts: &[&'static [u8]],
    ) -> Self {
        let mut typesetter = Self::new();
        typesetter.embed(fonts);
        typesetter
    }

    fn over(system_fonts: bool) -> Self {
        Self {
            fonts: FontContext {
                collection: Collection::new(
                    CollectionOptions {
                        shared: false,
                        system_fonts,
                    },
                ),
                source_cache: SourceCache::default(),
            },
            layouts: LayoutContext::new(),
            scaler: ScaleContext::new(),
            glyph: Image::new(),
            embedded: Vec::new(),
        }
    }

    fn embed(&mut self, fonts: &[&'static [u8]]) {
        let collection = &mut self.fonts.collection;
        for font in fonts {
            let added = collection.register_fonts(
                Blob::new(Arc::new(*font)),
                None,
            );
            for (family, _) in added {
                self.embedded.extend(
                    collection
                        .family_name(family)
                        .map(str::to_owned),
                );
            }
        }
    }

    /// 居中排。原文、译文各最多 2 行,放不下就缩字号。
    /// 空白的、或字号与宽度不成数的,那一份就不排。
    pub(crate) fn set(
        &mut self,
        text: &str,
        gloss: Option<&str>,
        spec: TypeSpec,
    ) -> Setting {
        let words = self.fit(
            text,
            WORDS,
            spec.size_px,
            spec.width_px,
        );
        let gloss = gloss.and_then(|gloss| {
            self.fit(
                gloss,
                GLOSS,
                spec.gloss_px,
                spec.width_px,
            )
        });
        let padding = (spec.size_px * PADDING).ceil();
        let mut bottom = padding;
        let mut width = 0.0_f32;
        let mut placed = Vec::new();
        for (voice, layout) in
            [(WORDS, words), (GLOSS, gloss)]
        {
            let Some(layout) = layout else { continue };
            width = width.max(layout.width());
            let top = bottom.round();
            bottom =
                top + layout.height() + spec.size_px * GAP;
            placed.push((voice.channel, top, layout));
        }
        if placed.is_empty() {
            return blank(1.0, 1.0);
        }
        let mut page = blank(
            width + 2.0 * padding,
            bottom - spec.size_px * GAP + padding,
        );
        if let Some((_, top, layout)) = placed.first() {
            page.first_line_y = top + first_middle(layout);
        }
        for (channel, top, layout) in &placed {
            self.print(layout, *top, *channel, &mut page);
        }
        page
    }

    fn fit(
        &mut self,
        text: &str,
        voice: Voice,
        size: f32,
        width: f32,
    ) -> Option<Layout<()>> {
        let text = text.trim();
        let usable =
            |v: f32| v.is_finite() && v >= SMALLEST;
        if text.is_empty()
            || !usable(size)
            || !usable(width)
        {
            return None;
        }
        let mut size = size;
        loop {
            let mut layout =
                self.lay(text, voice.weight, size);
            let fits =
                break_lines(&mut layout, width, voice.rows);
            if fits || size <= SMALLEST {
                layout.align(
                    Alignment::Center,
                    AlignmentOptions {
                        align_when_overflowing: true,
                        last_line_alignment: None,
                    },
                );
                return Some(layout);
            }
            size = (size
                * shrink(&layout, width, voice.rows))
            .max(SMALLEST);
        }
    }

    /// 还没折行的一段。
    fn lay(
        &mut self,
        text: &str,
        weight: f32,
        size: f32,
    ) -> Layout<()> {
        let tongue = Tongue::of(text);
        let latin = families(&self.embedded, tongue, false);
        let wide = families(&self.embedded, tongue, true);
        let mut builder = self.layouts.ranged_builder(
            &mut self.fonts,
            text,
            1.0,
            true,
        );
        builder.push_default(StyleProperty::FontSize(size));
        builder.push_default(FontWeight::new(weight));
        builder.push_default(LineHeight::FontSizeRelative(
            LEADING,
        ));
        builder.push_default(StyleProperty::Locale(
            tongue.language(),
        ));
        builder.push_default(latin.as_slice());
        for span in wide_spans(text) {
            builder.push(wide.as_slice(), span);
        }
        builder.build(text)
    }

    fn print(
        &mut self,
        layout: &Layout<()>,
        top: f32,
        channel: usize,
        page: &mut Setting,
    ) {
        // 折行的框左右居中摆进图里。
        let left = (page.width as f32
            - layout.layout_max_advance())
            / 2.0;
        for line in layout.lines() {
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) =
                    item
                {
                    self.print_run(
                        &run,
                        [left, top],
                        channel,
                        page,
                    );
                }
            }
        }
    }

    fn print_run(
        &mut self,
        glyphs: &GlyphRun<'_, ()>,
        origin: [f32; 2],
        channel: usize,
        page: &mut Setting,
    ) {
        let run = glyphs.run();
        let font = run.font();
        let Some(face) = FontRef::from_index(
            font.data.data(),
            font.index as usize,
        ) else {
            return;
        };
        let mut scaler = self
            .scaler
            .builder_with_id(
                face,
                [font.data.id(), u64::from(font.index)],
            )
            .size(run.font_size())
            .normalized_coords(
                run.normalized_coords()
                    .iter()
                    .map(|coord| coord.to_bits()),
            )
            .build();
        let bold = if run.synthesis().embolden() {
            run.font_size() * EMBOLDEN
        } else {
            0.0
        };
        for glyph in glyphs.positioned_glyphs() {
            let Ok(id) = u16::try_from(glyph.id) else {
                continue;
            };
            let (x, y) =
                (origin[0] + glyph.x, origin[1] + glyph.y);
            // 描粗把轮廓整个往右上推了 `bold`,在这里收回来。
            // swash 的纵轴朝上。
            let offset = Vector::new(
                x - x.floor() - bold,
                y.floor() - y - bold,
            );
            self.glyph.clear();
            Render::new(&[Source::Outline])
                .offset(offset)
                .embolden(bold)
                .render_into(
                    &mut scaler,
                    id,
                    &mut self.glyph,
                );
            stamp(
                &self.glyph,
                [x.floor() as i32, y.floor() as i32],
                channel,
                page,
            );
        }
    }
}

/// 整段按哪种语言排:决定汉字用哪国的字形。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tongue {
    Japanese,
    Korean,
}

impl Tongue {
    /// 有谚文就是韩文,其余都按日文。
    fn of(text: &str) -> Self {
        let hangul = |letter: char| {
            matches!(
                letter,
                '\u{1100}'..='\u{11FF}'
                    | '\u{3130}'..='\u{318F}'
                    | '\u{AC00}'..='\u{D7FF}'
            )
        };
        if text.chars().any(hangul) {
            Self::Korean
        } else {
            Self::Japanese
        }
    }

    fn language(self) -> Option<Language> {
        let tag = match self {
            Self::Japanese => "ja",
            Self::Korean => "ko",
        };
        Language::parse(tag).ok()
    }

    /// 点名要的系统字体,桌面与安卓装的都是思源黑体这一家。
    /// 不靠系统自己回退:桌面上按「日文」问到的可能是等宽字体。
    fn faces(self) -> [&'static str; 2] {
        match self {
            Self::Japanese => {
                ["Noto Sans CJK JP", "Noto Sans JP"]
            }
            Self::Korean => {
                ["Noto Sans CJK KR", "Noto Sans KR"]
            }
        }
    }
}

/// 从先到后用哪些字体。汉字、假名、谚文(`wide`)先找系统里
/// 对应语言的那份:内嵌的那份汉字是简体字形。其余先用内嵌的。
fn families(
    embedded: &[String],
    tongue: Tongue,
    wide: bool,
) -> Vec<FontFamilyName<'_>> {
    let mut names: Vec<_> = embedded
        .iter()
        .map(|name| FontFamilyName::named(name))
        .collect();
    let at = if wide { 0 } else { names.len() };
    names.splice(
        at..at,
        tongue.faces().map(FontFamilyName::named),
    );
    names.push(GenericFamily::SansSerif.into());
    names
}

/// 汉字、假名、谚文与全角标点各在哪几段(字节)。
fn wide_spans(text: &str) -> Vec<Range<usize>> {
    let mut spans: Vec<Range<usize>> = Vec::new();
    for (start, letter) in text.char_indices() {
        // 从 CJK 部首起,往后都是东亚的字。
        if letter < '\u{2E80}' {
            continue;
        }
        let end = start + letter.len_utf8();
        match spans.last_mut() {
            Some(span) if span.end == start => {
                span.end = end;
            }
            _ => spans.push(start..end),
        }
    }
    spans
}

/// 折成最多 `rows` 行,放得下就把各行折匀,不留孤零零的
/// 一个字。返回放不放得下。
fn break_lines(
    layout: &mut Layout<()>,
    width: f32,
    rows: usize,
) -> bool {
    layout.break_all_lines(Some(width));
    let rows = rows.min(layout.len());
    let fits = |layout: &Layout<()>, width: f32| {
        layout.len() <= rows && layout.width() <= width
    };
    if !fits(layout, width) {
        return false;
    }
    if rows > 1 {
        let whole = layout.calculate_content_widths().max;
        let mut low = (whole / rows as f32).min(width);
        let mut high = width;
        for _ in 0..HALVINGS {
            let middle = (low + high) / 2.0;
            layout.break_all_lines(Some(middle));
            if fits(layout, middle) {
                high = middle;
            } else {
                low = middle;
            }
        }
        layout.break_all_lines(Some(high));
    }
    true
}

/// 放不下时字号该乘几:最长的词要放得进一行,全文要放得进
/// `rows` 行。折行有零头,一次未必够。
fn shrink(
    layout: &Layout<()>,
    width: f32,
    rows: usize,
) -> f32 {
    let content = layout.calculate_content_widths();
    (width / content.min)
        .min(width * rows as f32 / content.max)
        .min(SHRINK)
}

fn first_middle(layout: &Layout<()>) -> f32 {
    layout.get(0).map_or(0.0, |line| {
        let metrics = line.metrics();
        (metrics.block_min_coord + metrics.block_max_coord)
            / 2.0
    })
}

/// 一张没有字的图。长宽不成数时给 1×1。
fn blank(width: f32, height: f32) -> Setting {
    let width = (width.ceil() as u32).max(1);
    let height = (height.ceil() as u32).max(1);
    Setting {
        width,
        height,
        mask: vec![0; width as usize * height as usize * 2],
        first_line_y: 0.0,
    }
}

/// 把一个字印到图上,`pen` 是它在基线上的起点;出了图的部分
/// 不要,叠在一起的取浓的。
fn stamp(
    glyph: &Image,
    pen: [i32; 2],
    channel: usize,
    page: &mut Setting,
) {
    let placement = glyph.placement;
    let left = pen[0] + placement.left;
    let top = pen[1] - placement.top;
    let stride = placement.width.max(1) as usize;
    for (y, row) in
        (top..).zip(glyph.data.chunks_exact(stride))
    {
        for (x, ink) in (left..).zip(row) {
            if let Some(at) = cell(page, x, y) {
                let old = &mut page.mask[at + channel];
                *old = (*old).max(*ink);
            }
        }
    }
}

/// (x, y) 那个像素在 `mask` 里从哪开始。
fn cell(page: &Setting, x: i32, y: i32) -> Option<usize> {
    let x = u32::try_from(x).ok()?;
    let y = u32::try_from(y).ok()?;
    (x < page.width && y < page.height).then(|| {
        (y as usize * page.width as usize + x as usize) * 2
    })
}

#[cfg(test)]
mod tests;
