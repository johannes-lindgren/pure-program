//! Values that get a wider type, which hides something that matters to other code.
//! These errors belong to `correctness`, but need to know what functions do.

use pure_analysis::{Harm, Location, Widened, code_of};
use pure_correctness::{Errors, UNSAFE_MUTATION, UNSAFE_SPREAD};
use pure_typescript::Node;

use crate::purity::Purity;
use crate::rule::{FileContext, Related};

pub fn check<'a>(node: Node<'a>, context: &FileContext<'_, 'a>, errors: Errors) {
    const BOTH: [Errors; 2] = [Errors::one(UNSAFE_MUTATION), Errors::one(UNSAFE_SPREAD)];
    if !BOTH.iter().any(|&error| errors.has(error)) {
        return;
    }
    for widened in context.purity.widened_in(node) {
        let name = if widened.harm.is_spread() {
            UNSAFE_SPREAD
        } else {
            UNSAFE_MUTATION
        };
        if errors.has(Errors::one(name)) {
            let message = message_of(&widened, context.purity);
            let related = Related {
                place: Location::of(widened.site),
                message: match widened.harm {
                    Harm::Spread { .. } => "The spread is here.",
                    Harm::MayWrite { .. } => "The value may change here.",
                    _ => "The value changes here.",
                }
                .to_owned(),
            };
            context.report_with(name, widened.value, message, vec![related]);
        }
    }
}

fn message_of<'a>(widened: &Widened<'a>, purity: &Purity<'a>) -> String {
    let Widened {
        value,
        from,
        to,
        site,
        harm,
    } = widened;
    let value = code_of(*value);
    let (from, to) = (from.text(), to.text());
    let site = purity.code_at(*site);
    let types = format!("`{value}` is of type `{from}`, and here it gets the type `{to}`.");
    match harm {
        Harm::Write { place } => format!(
            "{types} Then {site} can put something in `{value}{place}` that its own type does not allow."
        ),
        Harm::Remove { place } => {
            format!("{types} Then {site} removes `{value}{place}`, which its own type always has.")
        }
        Harm::FixedList => format!(
            "{types} Then {site} adds, removes or moves items, while its own type tells what is at each place."
        ),
        Harm::MayWrite { place } => format!(
            "{types} Then {site} may put something in `{value}{place}` that its own type does not allow. If that only reads, use a `readonly` type there."
        ),
        Harm::Spread { names } => {
            let names: Vec<_> = names.iter().map(|name| format!("`{name}`")).collect();
            format!(
                "`{value}` also has {}, which the type `{to}` does not show. The spread of {site} copies that too, over the value that was there before.",
                names.join(", ")
            )
        }
    }
}
