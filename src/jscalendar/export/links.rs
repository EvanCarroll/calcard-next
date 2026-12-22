/*
 * SPDX-FileCopyrightText: 2020 Stalwart Labs LLC <hello@stalw.art>
 *
 * SPDX-License-Identifier: Apache-2.0 OR MIT
 */

//! `links` and `relatedTo`, which several kinds of object have, and what
//! their conversions share with the other maps of objects.

use super::{JSKey, JSMap, ical_component::ICalComponent};
use crate::json::{Key, Value};
use crate::{
    common::LinkRelation,
    icalendar::*,
    jscalendar::{JSCalendarId, JSCalendarProperty, JSCalendarValue, uuid5},
};

/// Whether `id`, the key of an object in a map, is the id the conversion
/// from iCalendar derives from `text`. Such an id is not written as a
/// `JSID`, since converting back derives it again.
pub(super) fn is_derived_id<I: JSCalendarId>(id: &JSKey<'_, I>, text: &str) -> bool {
    // The derived id is a UUID.
    id.with_str(|id| id.len() == 36 && uuid5(text) == id)
}

/// Adds to `entry` the parameter that `param` makes for each key of `set`
/// that is set: the value `known` has for the key, or its text.
pub(super) fn add_set_params<I: JSCalendarId, B: JSCalendarId>(
    entry: &mut ICalendarEntry,
    set: JSMap<'_, I, B>,
    param: impl Fn(ICalendarParameterValue) -> ICalendarParameter,
    known: impl Fn(&JSCalendarProperty<I>) -> Option<ICalendarParameterValue>,
) {
    for key in set.into_expanded_boolean_set() {
        let value = match &key {
            Key::Property(property) => known(property),
            _ => None,
        };
        entry.params.push(param(
            value.unwrap_or_else(|| ICalendarParameterValue::Text(key.into_string())),
        ));
    }
}

impl ICalendarComponent {
    /// Converts `links` to ATTACH, IMAGE, URL and LINK properties.
    pub(super) fn add_links<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        links: JSMap<'_, I, B>,
        ical_component: &mut Option<ICalComponent<'_, I, B>>,
    ) {
        let mut has_url = self
            .entries
            .iter()
            .any(|entry| entry.name == ICalendarProperty::Url);

        for (id, link) in links.into_vec() {
            let mut entry = ICalendarEntry::new(ICalendarProperty::Link);
            let mut link_rel = None;
            let mut title = None;
            let mut has_display = false;
            let mut is_derived_key = false;

            for (member, value) in link.into_expanded_object() {
                match (member, value) {
                    (
                        Key::Property(JSCalendarProperty::Type | JSCalendarProperty::ICalendar),
                        _,
                    ) => {}
                    (Key::Property(JSCalendarProperty::Href), Value::Str(text)) => {
                        is_derived_key = is_derived_id(&id, text.as_ref());
                        entry
                            .values
                            .push(ICalendarValue::Uri(Uri::parse(text.into_owned())));
                    }
                    (Key::Property(JSCalendarProperty::ContentType), Value::Str(text)) => {
                        entry
                            .params
                            .push(ICalendarParameter::fmttype(text.into_owned()));
                    }
                    (Key::Property(JSCalendarProperty::Size), Value::Number(number))
                        if let Some(size) = number.to_integer::<u64>() =>
                    {
                        entry.params.push(ICalendarParameter::size(size));
                    }
                    (
                        Key::Property(JSCalendarProperty::Rel),
                        Value::Element(JSCalendarValue::LinkRelation(relation)),
                    ) => {
                        link_rel = Some(relation);
                    }
                    (Key::Property(JSCalendarProperty::Display), Value::Object(display)) => {
                        has_display = true;
                        add_set_params(&mut entry, display, ICalendarParameter::display, |key| {
                            match key {
                                JSCalendarProperty::LinkDisplay(display) => {
                                    Some(ICalendarParameterValue::Display((*display).into()))
                                }
                                _ => None,
                            }
                        });
                    }
                    (Key::Property(JSCalendarProperty::Title), Value::Str(text)) => {
                        title = Some(text.into_owned());
                    }
                    (member, value) => {
                        self.insert_nested_jsprop(&JSCalendarProperty::Links, &id, &member, &value);
                    }
                }
            }

            entry.name = link_property(link_rel.as_ref(), has_display);

            let link_id = id.into_string();
            let mut entry = entry.restore_converted_with_id(
                &[JSCalendarProperty::Links],
                ical_component,
                Some(link_id.as_str()),
            );
            if !is_derived_key {
                entry.add_param(ICalendarParameter::jsid(link_id));
            };

            // At most one URL property is allowed per component
            if entry.name == ICalendarProperty::Url {
                if !has_url {
                    has_url = true;
                } else {
                    entry.name = ICalendarProperty::Link;
                }
            }

            /*
             The LINKREL parameter is not specified for the ATTACH, IMAGE and URL properties.
             For interoperability, implementations SHOULD NOT set the LINKREL parameter on
             these properties.
            */

            if let Some(relation) = link_rel
                && entry.name == ICalendarProperty::Link
            {
                entry.add_param(ICalendarParameter::linkrel(relation));
            }

            /*
             The "title" property converts to the FILENAME parameter for the ATTACH and IMAGE
             properties. It converts to the LABEL parameter for the LINK and URL properties.
            */

            if let Some(title) = title {
                entry.add_param(
                    if matches!(
                        entry.name,
                        ICalendarProperty::Attach | ICalendarProperty::Image
                    ) {
                        ICalendarParameter::filename(title)
                    } else {
                        ICalendarParameter::label(title)
                    },
                );
            }

            self.entries.push(entry);
        }
    }

    /// Converts `relatedTo` to RELATED-TO properties.
    pub(super) fn add_relations<I: JSCalendarId, B: JSCalendarId>(
        &mut self,
        relations: JSMap<'_, I, B>,
        ical_component: &mut Option<ICalComponent<'_, I, B>>,
    ) {
        for (uid, relation) in relations.into_vec() {
            let mut entry = ICalendarEntry::new(ICalendarProperty::RelatedTo);

            for (member, value) in relation.into_expanded_object() {
                match (member, value) {
                    (Key::Property(JSCalendarProperty::Relation), Value::Object(relation)) => {
                        add_set_params(&mut entry, relation, ICalendarParameter::reltype, |key| {
                            match key {
                                JSCalendarProperty::RelationValue(relation) => {
                                    Some(ICalendarParameterValue::Reltype((*relation).into()))
                                }
                                _ => None,
                            }
                        });
                    }
                    (
                        Key::Property(JSCalendarProperty::Type | JSCalendarProperty::ICalendar),
                        _,
                    ) => {}
                    (member, value) => {
                        self.insert_nested_jsprop(
                            &JSCalendarProperty::RelatedTo,
                            &uid,
                            &member,
                            &value,
                        );
                    }
                }
            }

            self.entries.push(
                entry
                    .with_value(uid.into_string())
                    .restore_converted(&[JSCalendarProperty::RelatedTo], ical_component),
            );
        }
    }
}

/// The property a Link converts to.
///
/// Which iCalendar property to choose is implementation-specific. As a
/// guideline, stopping at the first matching criteria:
///
/// 1. Choose ATTACH if the "rel" property value is "enclosure".
/// 2. Choose IMAGE if the "rel" property value is "icon".
/// 3. Choose URL if the "rel" property value is "describedby" and no URL
///    property is set in the iCalendar component.
/// 4. Choose LINK otherwise.
fn link_property(relation: Option<&LinkRelation>, has_display: bool) -> ICalendarProperty {
    match relation {
        Some(LinkRelation::Enclosure) => ICalendarProperty::Attach,
        Some(LinkRelation::Icon) => ICalendarProperty::Image,
        Some(LinkRelation::Describedby) => ICalendarProperty::Url,
        None if has_display => ICalendarProperty::Image,
        _ => ICalendarProperty::Link,
    }
}
