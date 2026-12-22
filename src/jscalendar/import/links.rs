/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! ATTACH, IMAGE, LINK and URL, which are Links, and RELATED-TO.

use crate::{
    common::{IanaString, LinkRelation},
    icalendar::{
        ICalendarParameter, ICalendarParameterName, ICalendarParameterValue, ICalendarProperty,
    },
    jscalendar::{
        JSCalendarId, JSCalendarProperty, JSCalendarRelation, JSCalendarType, JSCalendarValue,
        import::{ComponentConverter, EntryState, JSMap, Outcome, Values},
    },
    json::{Key, Map, Value},
};

impl<I: JSCalendarId, B: JSCalendarId> ComponentConverter<'_, I, B> {
    /// ATTACH, IMAGE, LINK or URL is a Link. All but LINK imply its `rel`.
    pub(super) fn link(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        use ICalendarParameterName as Param;

        let (extract, relation): (&[Param], _) = match entry.entry.name {
            ICalendarProperty::Attach => (
                &[Param::Fmttype, Param::Filename, Param::Size, Param::Jsid],
                Some(LinkRelation::Enclosure),
            ),
            ICalendarProperty::Image => (
                &[
                    Param::Display,
                    Param::Fmttype,
                    Param::Filename,
                    Param::Size,
                    Param::Jsid,
                ],
                Some(LinkRelation::Icon),
            ),
            ICalendarProperty::Url => (
                &[Param::Label, Param::Jsid],
                Some(LinkRelation::Describedby),
            ),
            _ => (
                &[Param::Fmttype, Param::Label, Param::Linkrel, Param::Jsid],
                None,
            ),
        };
        let Some(uri) = values.take_text() else {
            return Outcome::Recorded;
        };

        entry.map_name = true;
        self.state.map_named_entry(
            entry,
            extract,
            JSCalendarProperty::Links,
            (JSCalendarProperty::Href, uri),
            JSCalendarType::Link,
            relation.map(|relation| {
                (
                    Key::Property(JSCalendarProperty::Rel),
                    Value::Element(JSCalendarValue::LinkRelation(relation)),
                )
            }),
            None,
        );
        Outcome::Recorded
    }

    /// RELATED-TO is a Relation, with each RELTYPE in its `relation`.
    pub(super) fn related_to(&mut self, entry: &mut EntryState<I>, values: &mut Values) -> Outcome {
        let Some(uid) = values.take_text() else {
            return Outcome::Recorded;
        };
        let mut relations: JSMap<I, B> = Map::from(vec![]);
        for param in std::mem::take(&mut entry.entry.params) {
            match (param.name, param.value) {
                (ICalendarParameterName::Reltype, ICalendarParameterValue::Reltype(reltype)) => {
                    relations.insert(
                        match JSCalendarRelation::try_from(reltype) {
                            Ok(relation) => {
                                Key::Property(JSCalendarProperty::RelationValue(relation))
                            }
                            Err(other) => Key::Borrowed(other.as_str()),
                        },
                        Value::Bool(true),
                    );
                }
                (ICalendarParameterName::Reltype, ICalendarParameterValue::Text(reltype)) => {
                    relations.insert(Key::Owned(reltype), Value::Bool(true));
                }
                (name, value) => {
                    entry.entry.params.push(ICalendarParameter { name, value });
                }
            }
        }

        entry.converted_to = Some(self.state.converted_to_pointer([
            JSCalendarProperty::<I>::RelatedTo.to_cow().as_ref(),
            uid.as_str(),
        ]));

        self.state
            .with_object(JSCalendarProperty::RelatedTo, |related| {
                related.insert(
                    Key::Owned(uid),
                    Value::Object(Map::from(if !relations.is_empty() {
                        vec![(
                            Key::Property(JSCalendarProperty::Relation),
                            Value::Object(relations),
                        )]
                    } else {
                        vec![]
                    })),
                );
            });
        Outcome::Recorded
    }
}
