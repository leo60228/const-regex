//! Proc macro to match regexes in const fns. The regex must be a string literal, but the bytes
//! matched can be any value.
//!
//! The macro expects an `&[u8]`, but you can easily use `str::as_bytes`.
//!
//! Matching follows the usual regex search semantics: it returns `true` if
//! the pattern matches anywhere in the input. A leading `^` anchors the
//! match to the start of the input, and a trailing `$` requires the match to
//! end at the end of the input, so `^[a-z]+$` only matches inputs that
//! consist entirely of lowercase ASCII letters.
//!
//! ```
//! const fn this_crate(bytes: &[u8]) -> bool {
//!     const_regex::match_regex!("^(meta-)*regex matching", bytes)
//! }
//!
//! assert!(this_crate(b"meta-meta-regex matching"));
//! assert!(!this_crate(b"a good idea"));
//! ```

use proc_macro2::TokenStream;
use quote::quote;
use regex_automata::{
    Anchored, Input,
    dfa::{Automaton, dense},
    util::primitives::StateID,
};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;
use syn::{parse::*, *};

#[derive(Clone, PartialEq)]
enum State {
    Match,
    Dead,
    Transitions(BTreeMap<usize, BTreeSet<u8>>),
}

fn range_to_tokens(range: RangeInclusive<u8>) -> TokenStream {
    let (start, end) = range.into_inner();
    if start == end {
        quote!(#start)
    } else {
        quote!(#start..=#end)
    }
}

impl State {
    fn from_regex(regex: &impl Automaton, state: StateID) -> Self {
        if regex.is_match_state(state) {
            Self::Match
        } else if regex.is_dead_state(state) {
            Self::Dead
        } else {
            let mut transitions = BTreeMap::new();

            for byte in 0..=255 {
                let next = regex.next_state(state, byte).as_usize();
                transitions
                    .entry(next)
                    .or_insert_with(BTreeSet::new)
                    .insert(byte);
            }

            Self::Transitions(transitions)
        }
    }

    fn handle(&self, byte: &Ident, states: &BTreeMap<usize, State>) -> Expr {
        match self {
            Self::Match => parse_quote!(return true),
            Self::Dead => parse_quote!(return false),
            Self::Transitions(transitions) => {
                let branches = transitions.iter().map(|(target, bytes)| {
                    let mut ranges = vec![];
                    let mut range: Option<RangeInclusive<u8>> = None;
                    for &byte in bytes {
                        if let Some(range) = &mut range {
                            if *range.end() == byte - 1 {
                                *range = *range.start()..=byte;
                                continue;
                            } else {
                                ranges.push(range_to_tokens(range.clone()));
                            }
                        }
                        range = Some(byte..=byte);
                    }

                    if let Some(range) = range {
                        ranges.push(range_to_tokens(range));
                    }

                    let handler = match states[target] {
                        Self::Match => quote!(return true),
                        Self::Dead => quote!(return false),
                        _ => quote!(#target),
                    };

                    quote!(#(#ranges)|* => #handler)
                });

                parse_quote! {
                    match #byte {
                        #(#branches),*
                    }
                }
            }
        }
    }
}

struct Dfa {
    start: usize,
    states: BTreeMap<usize, State>,
    /// States from which the end-of-input transition reaches a match state.
    /// Checked once the whole input has been consumed, so patterns ending in
    /// `$` only match when the match ends at the end of the input.
    eoi_matches: BTreeSet<usize>,
}

impl Dfa {
    fn add_states(&mut self, regex: &impl Automaton, id: StateID) {
        let id = id.as_usize();
        let state = State::from_regex(regex, StateID::must(id));

        self.states.insert(id, state.clone());

        if let State::Transitions(transitions) = &state {
            for target in transitions.keys() {
                if !self.states.contains_key(target) {
                    self.add_states(regex, StateID::must(*target));
                }
            }
        }
    }

    fn from_regex(regex: &impl Automaton, start: StateID) -> Self {
        let mut dfa = Self {
            start: start.as_usize(),
            states: BTreeMap::new(),
            eoi_matches: BTreeSet::new(),
        };

        dfa.add_states(regex, start);

        for id in dfa.states.keys() {
            let eoi = regex.next_eoi_state(StateID::must(*id));
            if regex.is_match_state(eoi) {
                dfa.eoi_matches.insert(*id);
            }
        }

        dfa
    }

    fn handle(&self, input: &Ident) -> Expr {
        let byte = parse_quote!(byte);
        let start = self.start;

        let branches = self.states.iter().map(|(id, state)| {
            let body = state.handle(&byte, &self.states);
            quote!(#id => #body)
        });

        // Once every byte is consumed, a match may still be pending on the
        // end-of-input transition (e.g. for a trailing `$`).
        let eoi_check = if self.eoi_matches.is_empty() {
            quote!(return false)
        } else {
            let ids = self.eoi_matches.iter();
            quote!(return matches!(state, #(#ids)|*))
        };

        parse_quote! {{
            let mut i = 0;
            let mut state = #start;

            while i < #input.len() {
                let #byte = #input[i];

                state = match state {
                    #(#branches,)*
                    #[allow(unconditional_panic)]
                    _ => [][0],
                };

                i += 1;
            }

            #eoi_check
        }}
    }
}

fn build_dfa(pattern: &str) -> Dfa {
    // A pattern starting with `^` can only match at the start of the input,
    // so walk the DFA from its anchored start state, like the original crate
    // did by stripping the `^` and building an anchored DFA. Anything else
    // starts from the unanchored start state, which may skip bytes until a
    // match begins. The `^` itself stays in the pattern: regex-automata 0.4
    // supports anchors, unlike the 0.1 release this crate used before.
    let anchored = pattern.starts_with('^');
    let dfa = dense::Builder::new()
        .configure(dense::DFA::config().byte_classes(false).minimize(true))
        .build(pattern)
        .unwrap_or_else(|err| panic!("const-regex: failed to compile regex {pattern:?}: {err}"));

    let input = Input::new(b"").anchored(if anchored {
        Anchored::Yes
    } else {
        Anchored::No
    });
    let start = dfa.start_state_forward(&input).unwrap_or_else(|err| {
        panic!("const-regex: failed to find start state for {pattern:?}: {err}")
    });

    Dfa::from_regex(&dfa, start)
}

struct Args {
    regex: String,
    expr: Expr,
}

impl Parse for Args {
    fn parse(input: ParseStream) -> Result<Self> {
        let regex_lit: LitStr = input.parse()?;
        let _comma_token: Token![,] = input.parse()?;
        let expr = input.parse()?;

        Ok(Self {
            regex: regex_lit.value(),
            expr,
        })
    }
}

/// See crate documentation.
#[proc_macro]
pub fn match_regex(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let args = parse_macro_input!(input as Args);
    let dfa = build_dfa(&args.regex);
    let input_token = parse_quote!(input);
    let block = dfa.handle(&input_token);
    let input_expr = args.expr;

    let tokens = quote! {{
        const fn match_regex(#input_token: &[u8]) -> bool {
            #block
        }

        match_regex(#input_expr)
    }};

    tokens.into()
}
