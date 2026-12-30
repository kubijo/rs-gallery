//! The `#[scene]` inventory registration attribute.

use heck::ToTitleCase;
use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::{format_ident, quote};
use syn::{
    FnArg, Ident, ItemFn, LitStr, ReturnType, Token, Type,
    parse::{Parse, ParseStream},
    parse_macro_input,
};

/// `#[scene]`,
/// `#[scene("name")]`,
/// `#[scene(default)]`,
/// `#[scene("name", default)]`,
/// `#[scene(order = N)]`.
struct Args {
    name: Option<String>,
    default: bool,
    /// Sort position within the group; unset sorts last, by name.
    order: u32,
}

impl Parse for Args {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let name = if input.peek(LitStr) {
            let lit = input.parse::<LitStr>()?.value();
            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
            }
            Some(lit)
        } else {
            None
        };

        let mut default = false;
        let mut order = u32::MAX;
        while !input.is_empty() {
            let kw: Ident = input.parse()?;
            if kw == "default" {
                default = true;
            } else if kw == "order" {
                input.parse::<Token![=]>()?;
                order = input.parse::<syn::LitInt>()?.base10_parse()?;
            } else {
                return Err(syn::Error::new(
                    kw.span(),
                    "expected `default` or `order = N`",
                ));
            }
            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(Self {
            name,
            default,
            order,
        })
    }
}

#[proc_macro_attribute]
pub fn scene(attr: TokenStream, item: TokenStream) -> TokenStream {
    let func = parse_macro_input!(item as ItemFn);
    let ident = &func.sig.ident;
    let args = if attr.is_empty() {
        Args {
            name: None,
            default: false,
            order: u32::MAX,
        }
    } else {
        match syn::parse::<Args>(attr) {
            Ok(args) => args,
            Err(e) => return e.to_compile_error().into(),
        }
    };
    let name = args
        .name
        .unwrap_or_else(|| ident.to_string().to_title_case());
    let default = args.default;
    let order = args.order;
    // The scene's own source, for the shell's Source tab.
    let source = {
        let file: syn::File = syn::parse_quote! { #func };
        prettyplease::unparse(&file)
    };
    if func.sig.asyncness.is_some() {
        return syn::Error::new_spanned(&func.sig, "a scene cannot be async")
            .to_compile_error()
            .into();
    }
    let returns_unit = match &func.sig.output {
        ReturnType::Default => true,
        ReturnType::Type(_, output) => {
            matches!(output.as_ref(), Type::Tuple(tuple) if tuple.elems.is_empty())
        }
    };
    if !returns_unit {
        return syn::Error::new_spanned(&func.sig.output, "a scene must return `()`")
            .to_compile_error()
            .into();
    }
    let render = match func.sig.inputs.len() {
        2 => quote! { #ident },
        3 => {
            let Some(FnArg::Typed(globals)) = func.sig.inputs.iter().nth(2) else {
                return syn::Error::new_spanned(
                    &func.sig.inputs,
                    "a scene's third argument must be `globals: &Globals`",
                )
                .to_compile_error()
                .into();
            };
            let Type::Reference(reference) = globals.ty.as_ref() else {
                return syn::Error::new_spanned(
                    &globals.ty,
                    "a scene's third argument must be an immutable reference",
                )
                .to_compile_error()
                .into();
            };
            if reference.mutability.is_some() {
                return syn::Error::new_spanned(
                    &globals.ty,
                    "catalog globals are read-only while a scene renders",
                )
                .to_compile_error()
                .into();
            }
            let adapter = format_ident!("__gallery_render_{ident}");
            quote! {
                #adapter
            }
        }
        _ => {
            return syn::Error::new_spanned(
                &func.sig.inputs,
                "a scene takes `(ctx, ui)` or `(ctx, ui, globals: &Globals)`",
            )
            .to_compile_error()
            .into();
        }
    };
    let adapter = if func.sig.inputs.len() == 3 {
        let FnArg::Typed(globals) = func.sig.inputs.iter().nth(2).expect("third argument") else {
            unreachable!("validated above")
        };
        let Type::Reference(reference) = globals.ty.as_ref() else {
            unreachable!("validated above")
        };
        let ty = reference.elem.as_ref();
        let adapter = format_ident!("__gallery_render_{ident}");
        quote! {
            #[doc(hidden)]
            fn #adapter(
                ctx: &mut ::gallery::SceneCtx<'_>,
                ui: &mut ::gallery::egui::Ui,
            ) {
                let globals: crate::__GalleryGlobals = ctx.__gallery_globals::<#ty>();
                #ident(ctx, ui, &globals);
            }
        }
    } else {
        quote! {}
    };
    let vis = &func.vis;
    let key = scene_key_ident(ident);
    let caught = format_ident!("__gallery_caught_{ident}");
    quote! {
        #func
        #adapter
        // Compiled into the scenes dylib, so the scene's
        // panics are caught by the `std` that raised them.
        #[doc(hidden)]
        fn #caught(ctx: &mut ::gallery::SceneCtx<'_>, ui: &mut ::gallery::egui::Ui) {
            ::gallery::__run_scene(ctx, ui, #name, #render);
        }
        // A display name means the key can't be derived from the function's name.
        #[doc(hidden)]
        #[allow(non_upper_case_globals)]
        #vis const #key: ::gallery::SceneKey = ::gallery::SceneKey {
            module_path: ::core::module_path!(),
            name: #name,
        };
        ::gallery::inventory::submit! {
            ::gallery::SceneEntry {
                render: #caught,
                name: #name,
                module_path: ::core::module_path!(),
                default: #default,
                order: #order,
                source: #source,
            }
        }
    }
    .into()
}

fn scene_key_ident(scene: &Ident) -> Ident {
    format_ident!("__gallery_scene_{scene}")
}

/// `#[play(scene_fn)]`,
/// `#[play(scene_fn, video = "off")]`.
struct PlayArgs {
    scene: syn::Path,
    /// The variant of `gallery::Video` it names.
    video: Option<Ident>,
}

/// What `video` takes, as `gallery.toml`'s `[tests]` spells it,
/// and the variant of `gallery::Video` each stands for.
const VIDEOS: [(&str, &str); 3] = [("off", "Off"), ("failing", "Failing"), ("always", "Always")];

/// The words of [`VIDEOS`], as an error lists them.
fn videos() -> String {
    let [words @ .., last] = VIDEOS.map(|(word, _)| format!("{word:?}"));
    format!("{} or {last}", words.join(", "))
}

impl Parse for PlayArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let misshapen = |at: Span| {
            let shapes = r#"`#[play(scene_fn)]` or `#[play(scene_fn, video = "off")]`"#;
            syn::Error::new(
                at,
                format!("`#[play]` names its scene's function: {shapes}"),
            )
        };
        let unknown = |at: Span| {
            let expected = format!("expected `video = …` with {}", videos());
            syn::Error::new(at, expected)
        };
        let scene = input.parse().map_err(|e| misshapen(e.span()))?;
        let mut video = None;
        while !input.is_empty() {
            input
                .parse::<Token![,]>()
                .map_err(|e| misshapen(e.span()))?;
            if input.is_empty() {
                break;
            }
            let option: Ident = input.parse().map_err(|e| unknown(e.span()))?;
            if option != "video" {
                return Err(unknown(option.span()));
            }
            input.parse::<Token![=]>().map_err(|e| unknown(e.span()))?;
            let word: LitStr = input.parse().map_err(|e| unknown(e.span()))?;
            let known = VIDEOS.iter().find(|(known, _)| *known == word.value());
            let Some((_, variant)) = known else {
                let refusal = format!("{:?} is no video setting; use {}", word.value(), videos());
                return Err(syn::Error::new(word.span(), refusal));
            };
            if video.replace(Ident::new(variant, word.span())).is_some() {
                return Err(syn::Error::new(option.span(), "`video` is set twice"));
            }
        }
        Ok(Self { scene, video })
    }
}

/// An interaction script for a scene: `#[play(scene_fn)]`
/// on a `fn(&mut Play) -> PlayResult`.
///
/// A scene can have several, each known by its function's name.
/// The path is where the scene fn is defined: `#[scene]`
/// puts its key there, not behind a `use`.
///
/// `#[play(scene_fn, video = "off")]` sets which videos
/// the catalog's tests keep of this play, in the words
/// of `[tests] video` in `gallery.toml`, which it outranks.
#[proc_macro_attribute]
pub fn play(attr: TokenStream, item: TokenStream) -> TokenStream {
    let func = parse_macro_input!(item as ItemFn);
    let args = parse_macro_input!(attr as PlayArgs);
    registered(args, &func)
        .unwrap_or_else(|e| e.to_compile_error())
        .into()
}

/// `func`, registered as a play.
fn registered(args: PlayArgs, func: &ItemFn) -> syn::Result<proc_macro2::TokenStream> {
    let PlayArgs { mut scene, video } = args;
    let video = match video {
        Some(variant) => quote! { ::core::option::Option::Some(::gallery::Video::#variant) },
        None => quote! { ::core::option::Option::None },
    };
    let Some(last) = scene.segments.last_mut() else {
        let refusal = "`#[play]` needs the scene's function";
        return Err(syn::Error::new_spanned(&scene, refusal));
    };
    last.ident = scene_key_ident(&last.ident);
    if func.sig.asyncness.is_some() {
        let refusal = "a play cannot be async";
        return Err(syn::Error::new_spanned(&func.sig, refusal));
    }
    let ident = &func.sig.ident;
    let name = ident.to_string();
    let guarded = format_ident!("__gallery_play_{ident}");
    Ok(quote! {
        #func
        // Compiled into the scenes dylib, so the play's panics are caught by the `std` that raised them.
        #[doc(hidden)]
        fn #guarded(play: &mut ::gallery::Play<'_>) -> ::gallery::PlayResult {
            ::gallery::__run_play(play, #ident)
        }
        ::gallery::inventory::submit! {
            ::gallery::PlayEntry {
                scene: #scene,
                name: #name,
                module_path: ::core::module_path!(),
                file: ::core::file!(),
                video: #video,
                run: #guarded,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(args: &str) -> String {
        let refusal = syn::parse_str::<PlayArgs>(args).err();
        refusal.expect("it is refused").to_string()
    }

    /// Whether `#[play(args)]` gives its entry `field`.
    fn sets(args: &str, field: &proc_macro2::TokenStream) -> bool {
        let args = syn::parse_str(args).expect("it is taken");
        let play = syn::parse_quote! { fn at_night(p: &mut Play) -> PlayResult { Ok(()) } };
        let entry = registered(args, &play).expect("a play").to_string();
        entry.contains(&field.to_string())
    }

    #[test]
    fn a_play_sets_its_video_in_the_words_of_gallery_toml() {
        let tests = |word: &str| {
            let tests = format!("video = {word:?}");
            toml::from_str::<gallery_build::Tests>(&tests)
        };
        let refusal = tests("").expect_err("no word").to_string();
        let words = VIDEOS.map(|(word, _)| format!("`{word}`")).join(", ");
        assert!(refusal.contains(&format!("one of {words}\n")), "{refusal}");
        for (word, variant) in VIDEOS {
            let of_every_play = tests(word).expect("it is taken").video;
            assert_eq!(format!("{of_every_play:?}"), variant);
            let variant = format_ident!("{variant}");
            let own = quote! { video: ::core::option::Option::Some(::gallery::Video::#variant) };
            let args = format!("scenes::light, video = {word:?}");
            assert!(sets(&args, &own), "{args}");
        }
    }

    #[test]
    fn a_play_without_a_video_setting_has_none() {
        for args in ["light", "light,", "super::light"] {
            let none = quote! { video: ::core::option::Option::None };
            assert!(sets(args, &none), "{args}");
        }
    }

    #[test]
    fn a_misspelt_option_or_value_is_refused_naming_the_valid_ones() {
        let options = r#"expected `video = …` with "off", "failing" or "always""#;
        for args in [
            r#"light, vidoe = "off""#,
            r#"light, "off""#,
            "light, video",
            "light, video = off",
            "light, video = false",
        ] {
            assert_eq!(refused(args), options, "{args}");
        }
        assert_eq!(
            refused(r#"light, video = "of""#),
            r#""of" is no video setting; use "off", "failing" or "always""#
        );
    }

    #[test]
    fn an_option_set_twice_or_without_its_scene_is_refused() {
        assert_eq!(
            refused(r#"light, video = "off", video = "always""#),
            "`video` is set twice"
        );
        for args in [
            "",
            r#""light""#,
            r#"video = "off""#,
            r#"video = "off", light"#,
            r#"light video = "off""#,
        ] {
            let refusal = refused(args);
            assert!(
                refusal.contains("names its scene's function"),
                "{args}: {refusal}"
            );
        }
    }
}
