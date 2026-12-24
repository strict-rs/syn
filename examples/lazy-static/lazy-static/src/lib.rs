#![feature(proc_macro_diagnostic)]

use proc_macro::TokenStream;
use quote::{quote, quote_spanned};
use syn::parse::{Parse, ParseStream, Result};
use syn::spanned::Spanned;
use syn::{Expr, Ident, Token, Type, Visibility, parse_macro_input};

/// Parses one `$VISIBILITY static ref $NAME: $TYPE = $EXPR;` declaration inside `lazy_static! { ... }`. Visibility is optional.
struct LazyStatic {
    visibility: Visibility,
    name: Ident,
    ty: Type,
    init: Expr,
}

impl Parse for LazyStatic {
    fn parse(input: ParseStream) -> Result<Self> {
        let visibility: Visibility = input.parse()?;
        input.parse::<Token![static]>()?;
        input.parse::<Token![ref]>()?;
        let name: Ident = input.parse()?;
        input.parse::<Token![:]>()?;
        let ty: Type = input.parse()?;
        input.parse::<Token![=]>()?;
        let init: Expr = input.parse()?;
        input.parse::<Token![;]>()?;
        Ok(LazyStatic {
            visibility,
            name,
            ty,
            init,
        })
    }
}

/// Initializes a shared value on its first dereference. Subsequent accesses borrow the same value.
///
/// This example implements the single-declaration form of the `lazy_static` crate's syntax. Storing the result of `Regex::new` lets each caller inspect a compilation error.
///
/// ```
/// use lazy_static::lazy_static;
/// use regex::Regex;
///
/// lazy_static! {
///     static ref USERNAME: Result<Regex, regex::Error> = Regex::new("^[a-z0-9_-]{3,16}$");
/// }
///
/// fn validate(name: &str) -> Result<bool, &'static regex::Error> {
///     USERNAME.as_ref().map(|pattern| pattern.is_match(name))
/// }
///
/// # fn main() -> Result<(), impl std::fmt::Debug> {
/// let accepted = validate("fergie");
/// let rejected = validate("will.i.am");
/// # match (accepted, rejected) {
/// #     (Ok(true), Ok(false)) => Ok(()),
/// #     observed => Err(observed),
/// # }
/// # }
/// ```
///
/// The initializer runs once even when the value is read twice.
///
/// ```
/// use lazy_static::lazy_static;
/// use std::sync::atomic::{AtomicUsize, Ordering};
///
/// static CALLS: AtomicUsize = AtomicUsize::new(0);
/// lazy_static! {
///     pub static ref FIRST: usize = CALLS.fetch_add(1, Ordering::Relaxed);
/// }
///
/// # fn main() -> Result<(), impl std::fmt::Debug> {
/// let before = CALLS.load(Ordering::Relaxed);
/// let first = *FIRST;
/// let second = *FIRST;
/// let after = CALLS.load(Ordering::Relaxed);
/// # match (before, first, second, after) {
/// #     (0, 0, 0, 1) => Ok(()),
/// #     observed => Err(observed),
/// # }
/// # }
/// ```
///
/// The macro rejects a unit literal as the initializer.
///
/// ```compile_fail
/// use lazy_static::lazy_static;
///
/// lazy_static! {
///     static ref UNIT: () = ();
/// }
/// ```
///
/// The declared type must implement [`Sync`] because multiple threads can borrow the value.
///
/// ```compile_fail,E0277
/// use lazy_static::lazy_static;
/// use std::cell::Cell;
///
/// lazy_static! {
///     static ref COUNTER: Cell<usize> = Cell::new(0);
/// }
/// ```
#[proc_macro]
pub fn lazy_static(input: TokenStream) -> TokenStream {
    let LazyStatic {
        visibility,
        name,
        ty,
        init,
    } = parse_macro_input!(input as LazyStatic);

    // The warning looks like this.
    //
    //     warning: come on, pick a more creative name
    //       --> src/main.rs:10:16
    //        |
    //     10 |     static ref FOO: String = "lazy_static".to_owned();
    //        |                ^^^
    if name == "FOO" {
        name.span()
            .unwrap()
            .warning("come on, pick a more creative name")
            .emit();
    }

    // The error looks like this.
    //
    //     error: I can't think of a legitimate use for lazily initializing the value `()`
    //       --> src/main.rs:10:27
    //        |
    //     10 |     static ref UNIT: () = ();
    //        |                           ^^
    if let Expr::Tuple(init) = &init
        && init.elems.is_empty()
    {
        init.span()
            .unwrap()
            .error("I can't think of a legitimate use for lazily initializing the value `()`")
            .emit();
    }

    // Assert that the static type implements Sync. If not, user sees an error
    // message like the following. We span this assertion with the field type's
    // line/column so that the error message appears in the correct place.
    //
    //     error[E0277]: `*const ()` cannot be shared between threads safely
    //       --> src/main.rs:10:21
    //        |
    //     10 |     static ref PTR: *const () = &();
    //        |                     ^^^^^^^^^ lazy_static requires a type that implements Sync
    //
    // The trait MustBeSync is defined below using `on_unimplemented` to
    // customize the error message.
    let assert_sync = quote_spanned! {ty.span()=>
        <#ty as MustBeSync>::CHECK
    };

    let expanded = quote! {
        #visibility struct #name;

        const _: () = {
            #[diagnostic::on_unimplemented(
                message = "`{Self}` cannot be shared between threads safely",
                label = "lazy_static requires a type that implements Sync",
            )]
            trait MustBeSync {
                const CHECK: () = ();
            }
            #[diagnostic::do_not_recommend]
            impl<T: ?::std::marker::Sized + ::std::marker::Sync> MustBeSync for T {}
            #assert_sync
        };

        impl ::std::ops::Deref for #name {
            type Target = #ty;

            fn deref(&self) -> &Self::Target {
                static ONCE: ::std::sync::Once = ::std::sync::Once::new();
                static mut VALUE: *mut #ty = 0 as *mut #ty;

                let do_init = || {
                    let value: #ty = #init;
                    unsafe { VALUE = ::std::boxed::Box::into_raw(::std::boxed::Box::new(value)) }
                };

                unsafe {
                    ONCE.call_once(do_init);
                    &*VALUE
                }
            }
        }
    };

    TokenStream::from(expanded)
}
