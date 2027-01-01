// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What a value evidently is.

use std::rc::Rc;

use om_struct::ModelRef;

#[derive(Clone)]
pub(super) enum Kind<'v> {
    /// A recordset. `is_self` tells that its real model may be an heir of this one.
    Records {
        model: ModelRef<'v>,
        is_self: bool,
    },
    /// A recordset of a model that is known only when the code runs: `self.env[name]`.
    AnyRecords,
    /// The class of a model: `cls` in a class method.
    Class(ModelRef<'v>),
    Environment,
    Super,
    /// A value of another package: neither it nor anything in it is a record.
    Foreign,
    /// An object of an ordinary class. It is not a record, but it may hold records.
    Object,
    /// Items of one kind: a list, a set, a generator.
    Items(Item<'v>),
    Tuple(Rc<[Option<Kind<'v>>]>),
    /// A dictionary with the kinds of its keys and values.
    Map(Item<'v>, Item<'v>),
}

/// A part of a container; `None` when its kind is not evident.
pub(super) type Item<'v> = Rc<Option<Kind<'v>>>;

impl PartialEq for Kind<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Records { model, is_self },
                Self::Records {
                    model: other,
                    is_self: is_also_self,
                },
            ) => model.name() == other.name() && is_self == is_also_self,
            (Self::Class(model), Self::Class(other)) => model.name() == other.name(),
            (Self::Items(item), Self::Items(other)) => item == other,
            (Self::Tuple(parts), Self::Tuple(others)) => parts == others,
            (Self::Map(key, value), Self::Map(other_key, other_value)) => {
                key == other_key && value == other_value
            }
            (Self::AnyRecords, Self::AnyRecords)
            | (Self::Environment, Self::Environment)
            | (Self::Super, Self::Super)
            | (Self::Foreign, Self::Foreign)
            | (Self::Object, Self::Object) => true,
            _ => false,
        }
    }
}

impl Kind<'_> {
    pub(super) fn items(item: Option<Self>) -> Self {
        Self::Items(Rc::new(item))
    }

    pub(super) fn tuple(parts: impl IntoIterator<Item = Option<Self>>) -> Self {
        Self::Tuple(parts.into_iter().collect())
    }

    /// The same when the model of the records is not certain.
    pub(super) fn of_any_model(self) -> Self {
        let part = |part: &Option<Self>| part.clone().map(Self::of_any_model);
        match self {
            Self::Records { .. } => Self::AnyRecords,
            Self::Items(item) => Self::items(part(&item)),
            Self::Tuple(parts) => Self::tuple(parts.iter().map(part)),
            Self::Map(key, value) => Self::Map(Rc::new(part(&key)), Rc::new(part(&value))),
            other => other,
        }
    }

    /// The kind of a variable that is either of the two; `None` when they differ.
    pub(super) fn joined(self, other: Self) -> Option<Self> {
        match (self, other) {
            (
                Self::Records { model, is_self },
                Self::Records {
                    model: other,
                    is_self: is_also_self,
                },
            ) => (model.name() == other.name()).then_some(Self::Records {
                model,
                is_self: is_self || is_also_self,
            }),
            (Self::AnyRecords, Self::Records { .. } | Self::AnyRecords)
            | (Self::Records { .. }, Self::AnyRecords) => Some(Self::AnyRecords),
            (Self::Object, Self::Foreign) | (Self::Foreign, Self::Object) => Some(Self::Object),
            (Self::Items(item), Self::Items(other)) => Some(Self::Items(either(&item, &other))),
            (Self::Map(key, value), Self::Map(other_key, other_value)) => Some(Self::Map(
                either(&key, &other_key),
                either(&value, &other_value),
            )),
            (one, other) => (one == other).then_some(one),
        }
    }

    /// The kind that suits all of them; `None` when one is not known.
    pub(super) fn common(kinds: impl IntoIterator<Item = Option<Self>>) -> Option<Self> {
        let mut kinds = kinds.into_iter();
        let first = kinds.next()??;
        kinds.try_fold(first, |joined, kind| joined.joined(kind?))
    }

    /// What a loop over the value gives.
    pub(super) fn item(&self) -> Option<Self> {
        match self {
            Self::Records { .. } | Self::AnyRecords | Self::Foreign => Some(self.clone()),
            Self::Items(item) | Self::Map(item, _) => (**item).clone(),
            Self::Tuple(parts) => Self::common(parts.iter().cloned()),
            Self::Class(_) | Self::Environment | Self::Super | Self::Object => None,
        }
    }

    /// What the variable at the position gets in `first, second = value`.
    pub(super) fn part(&self, position: usize) -> Option<Self> {
        match self {
            Self::Tuple(parts) => parts.get(position)?.clone(),
            _ => self.item(),
        }
    }
}

fn either<'v>(one: &Item<'v>, other: &Item<'v>) -> Item<'v> {
    Rc::new(Kind::common([(**one).clone(), (**other).clone()]))
}
