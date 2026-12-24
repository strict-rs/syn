use proc_macro::TokenStream;
use quote::{ToTokens, quote};
use std::collections::HashSet as Set;
use syn::fold::{self, Fold};
use syn::parse::{Parse, ParseStream, Result};
use syn::punctuated::Punctuated;
use syn::{BinOp, Expr, Ident, ItemFn, Local, Pat, Stmt, Token, parse_macro_input, parse_quote};

/// Parses the comma-separated identifiers inside the attribute's delimiters. For `#[trace_var(a, b, c)]`, the compiler passes `a, b, c` as the argument stream.
struct Args {
    vars: Set<Ident>,
}

impl Parse for Args {
    fn parse(input: ParseStream) -> Result<Self> {
        let vars = Punctuated::<Ident, Token![,]>::parse_terminated(input)?;
        Ok(Args {
            vars: vars.into_iter().collect(),
        })
    }
}

impl Args {
    /// Determines whether the given `Expr` is a path referring to one of the
    /// variables we intend to print. Expressions are used as the left-hand side
    /// of the assignment operator.
    fn should_print_expr(&self, e: &Expr) -> bool {
        if let Expr::Path(e) = e
            && let Some(ident) = e.path.get_ident()
            && self.vars.contains(ident)
        {
            true
        } else {
            false
        }
    }

    /// Determines whether the given `Pat` is an identifier equal to one of the
    /// variables we intend to print. Patterns are used as the left-hand side of
    /// a `let` binding.
    fn should_print_pat(&self, p: &Pat) -> bool {
        match p {
            Pat::Ident(p) => self.vars.contains(&p.ident),
            _ => false,
        }
    }

    /// Rewrites `VAR = INIT` as `{ VAR = INIT; println!("VAR = {:?}", VAR); }`. A compound assignment keeps its original operator so the trace shows the updated value.
    fn assign_and_print(&mut self, left: Expr, op: &dyn ToTokens, right: Expr) -> Expr {
        let right = fold::fold_expr(self, right);
        parse_quote!({
            #left #op #right;
            println!(concat!(stringify!(#left), " = {:?}"), #left);
        })
    }

    /// Rewrites `let VAR = INIT;` as `let VAR = { let VAR = INIT; println!("VAR = {:?}", VAR); VAR };`. The inner binding evaluates the initializer once and passes the value to the outer binding.
    fn let_and_print(&mut self, local: Local) -> Stmt {
        let Local { pat, init, .. } = local;
        let init = self.fold_expr(*init.unwrap().expr);
        let ident = match &pat {
            Pat::Ident(p) => &p.ident,
            _ => unreachable!(),
        };
        parse_quote! {
            let #pat = {
                #[allow(unused_mut)]
                let #pat = #init;
                println!(concat!(stringify!(#ident), " = {:?}"), #ident);
                #ident
            };
        }
    }
}

/// The `Fold` trait is a way to traverse an owned syntax tree and replace some
/// of its nodes.
///
/// Syn provides two other syntax tree traversal traits: `Visit` which walks a
/// shared borrow of a syntax tree, and `VisitMut` which walks an exclusive
/// borrow of a syntax tree and can mutate it in place.
///
/// All three traits have a method corresponding to each type of node in Syn's
/// syntax tree. All of these methods have default no-op implementations that
/// simply recurse on any child nodes. We can override only those methods for
/// which we want non-default behavior. In this case the traversal needs to
/// transform `Expr` and `Stmt` nodes.
impl Fold for Args {
    fn fold_expr(&mut self, e: Expr) -> Expr {
        match e {
            Expr::Assign(e) => {
                if self.should_print_expr(&e.left) {
                    self.assign_and_print(*e.left, &e.eq_token, *e.right)
                } else {
                    Expr::Assign(fold::fold_expr_assign(self, e))
                }
            }
            Expr::Binary(e) if is_assign_op(e.op) => {
                if self.should_print_expr(&e.left) {
                    self.assign_and_print(*e.left, &e.op, *e.right)
                } else {
                    Expr::Binary(fold::fold_expr_binary(self, e))
                }
            }
            _ => fold::fold_expr(self, e),
        }
    }

    fn fold_stmt(&mut self, s: Stmt) -> Stmt {
        match s {
            Stmt::Local(s) => {
                if s.init.is_some() && self.should_print_pat(&s.pat) {
                    self.let_and_print(s)
                } else {
                    Stmt::Local(fold::fold_local(self, s))
                }
            }
            _ => fold::fold_stmt(self, s),
        }
    }
}

fn is_assign_op(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::AddAssign(_)
            | BinOp::SubAssign(_)
            | BinOp::MulAssign(_)
            | BinOp::DivAssign(_)
            | BinOp::RemAssign(_)
            | BinOp::BitXorAssign(_)
            | BinOp::BitAndAssign(_)
            | BinOp::BitOrAssign(_)
            | BinOp::ShlAssign(_)
            | BinOp::ShrAssign(_)
    )
}

/// Prints selected variables after an initialized `let` binding, assignment, or compound assignment. Pass the variable names as comma-separated identifiers.
///
/// The first line is `p = 1`. Each iteration then prints the new product and the decremented value of `n`.
///
/// ```
/// use trace_var::trace_var;
///
/// #[trace_var(p, n)]
/// fn factorial(mut n: u64) -> u64 {
///     let mut p = 1;
///     while n > 1 {
///         p *= n;
///         n -= 1;
///     }
///     p
/// }
///
/// # fn main() -> Result<(), impl std::fmt::Debug> {
/// let product = factorial(8);
/// # match (product, factorial(0)) {
/// #     (40320, 1) => Ok(()),
/// #     observed => Err(observed),
/// # }
/// # }
/// ```
///
/// Only traced values need to implement [`Debug`](std::fmt::Debug). This prints `state = "pending"` followed by `state = "ready"` and leaves the job itself untraced.
///
/// ```
/// use trace_var::trace_var;
///
/// struct Job;
///
/// #[trace_var(state)]
/// fn prepare() -> (Job, &'static str) {
///     let job = Job;
///     let mut state = "pending";
///     state = "ready";
///     (job, state)
/// }
///
/// # fn main() -> Result<(), &'static str> {
/// let (job, state) = prepare();
/// # match (job, state) {
/// #     (Job, "ready") => Ok(()),
/// #     (Job, other) => Err(other),
/// # }
/// # }
/// ```
///
/// Selecting `job` requires a debug representation for `Job`.
///
/// ```compile_fail,E0277
/// use trace_var::trace_var;
///
/// struct Job;
///
/// #[trace_var(job)]
/// fn prepare() -> Job {
///     let job = Job;
///     job
/// }
/// ```
#[proc_macro_attribute]
pub fn trace_var(args: TokenStream, input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as ItemFn);

    // Parse the list of variables the user wanted to print.
    let mut args = parse_macro_input!(args as Args);

    // Use a syntax tree traversal to transform the function body.
    let output = args.fold_item_fn(input);

    // Hand the resulting function body back to the compiler.
    TokenStream::from(quote!(#output))
}
