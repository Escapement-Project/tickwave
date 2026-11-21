//! A schema's labels and values as a view writes them.

use escapement_tickwave_decode::{
    FieldDecl, FieldId, FieldType, Id, Item, KindDecl, KindId, Label, Op, Reason, Schema, Status,
    Store, Value, name,
};

#[test]
fn a_value_reads_in_its_fields_notation() {
    use escapement_tickwave_decode::Notation;
    let schema = Schema::new(vec![KindDecl::new("k").with_fields(vec![
        FieldDecl::new("address", FieldType::Word { bits: 12 }),
        FieldDecl::new("length", FieldType::Word { bits: 32 }).in_notation(Notation::Decimal),
        FieldDecl::new("mask", FieldType::Word { bits: 4 }).in_notation(Notation::Binary),
        FieldDecl::new("bits", FieldType::Bits { max: 16 }).in_notation(Notation::Binary),
        FieldDecl::new("bytes", FieldType::Bits { max: 16 }),
        FieldDecl::new("ack", FieldType::Name(vec![name("OK"), name("WAIT")])),
        FieldDecl::new("tms", FieldType::Bool),
    ])]);
    let text = |f, v: &Value| schema.value_text(KindId(0), FieldId(f), v);
    let word = |value, bits| Value::Word { value, bits };
    let bits = Value::Bits {
        bytes: vec![0b0000_0110, 0b1].into(),
        bits: 9,
    };
    assert_eq!(text(0, &word(0x2A, 12)), "0x02A");
    assert_eq!(text(1, &word(256, 32)), "256");
    assert_eq!(text(2, &word(0b0101, 4)), "0b0101");
    assert_eq!(
        text(3, &bits),
        "100000110",
        "the last bit first, as hex puts it"
    );
    assert_eq!(text(4, &bits), "0106");
    assert_eq!(text(5, &Value::Name(1)), "WAIT");
    assert_eq!(text(5, &Value::Name(2)), "?", "a name past the list");
    assert_eq!(text(6, &Value::Bool(true)), "1");
}

/// One closed item of kind 0 with `fields` set, as a store holds it.
fn item(fields: Vec<(u16, Value)>) -> Item {
    item_of(KindId(0), fields)
}

fn item_of(kind: KindId, fields: Vec<(u16, Value)>) -> Item {
    let id = Id::new(kind, 10);
    let mut ops = vec![Op::Open {
        id,
        parent: None,
        start: 10,
    }];
    for (f, value) in fields {
        ops.push(Op::Set {
            id,
            field: FieldId(f),
            value,
            span: None,
            driver: None,
        });
    }
    ops.push(Op::Close {
        id,
        end: 20,
        status: Status::Complete,
    });
    let mut store = Store::with_keep(vec![escapement_tickwave_decode::Span {
        start: 0,
        end: 100,
    }]);
    store.apply_batch(&ops, 4).unwrap();
    store.items()[&id].clone()
}

/// A transfer's kind, its labels listed fullest first.
fn transfers() -> Schema {
    let (dir, data) = (FieldId(0), FieldId(1));
    Schema::new(vec![
        KindDecl::new("transfer")
            .with_fields(vec![
                FieldDecl::new("dir", FieldType::Name(vec![name("read"), name("write")])),
                FieldDecl::new("data", FieldType::Word { bits: 8 }),
            ])
            .with_labels(vec![
                Label::default().field(dir).text(" ").field(data),
                Label::default().field(dir).text("  "),
            ]),
    ])
    .with_reasons(["not seen"])
}

const UNKNOWN: Value = Value::Unknown {
    reason: Reason(0),
    needs: None,
};
const BYTE: Value = Value::Word { value: 7, bits: 8 };

#[test]
fn an_item_is_headed_by_the_first_label_whose_fields_it_holds_and_knows() {
    let schema = transfers();
    let heading = |fields| schema.heading(&item(fields));
    assert_eq!(heading(vec![(0, Value::Name(0)), (1, BYTE)]), "read 0x07");
    assert_eq!(
        heading(vec![(0, Value::Name(1))]),
        "write",
        "the next label where the first names a field the item lacks, trimmed"
    );
    assert_eq!(
        heading(vec![(0, Value::Name(1)), (1, UNKNOWN)]),
        "write",
        "and where it would show a value the item could not know"
    );
    assert_eq!(
        heading(vec![(0, UNKNOWN)]),
        "transfer",
        "the kind's name where no label fits"
    );
    let bare = Schema::new(vec![KindDecl::new("pulse")]);
    assert_eq!(bare.heading(&item(vec![])), "pulse");
    let mut second = transfers();
    let pulse = KindDecl::new("pulse").with_labels(vec![Label::default().text("a pulse")]);
    second.kinds.insert(0, pulse);
    let fields = vec![(0, Value::Name(0)), (1, BYTE)];
    assert_eq!(
        second.heading(&item_of(KindId(1), fields)),
        "read 0x07",
        "its own kind's labels"
    );

    // The order decides, not the length: listed shortest first, the shortest heads it.
    let mut reversed = transfers();
    reversed.kinds[0].labels.reverse();
    let both = item(vec![(0, Value::Name(0)), (1, BYTE)]);
    assert_eq!(reversed.heading(&both), "read");
    assert_eq!(
        schema.heading_from(reversed.labels(KindId(0)), &both),
        "read"
    );
}

#[test]
fn a_label_is_written_for_an_item_and_the_first_that_applies_shows_what_it_could_not_know() {
    let schema = transfers();
    let labels = schema.labels(KindId(0));
    let unsure = item(vec![(0, Value::Name(1)), (1, UNKNOWN)]);
    assert!(labels.iter().all(|l| l.applies(&unsure)));
    assert_eq!(schema.label_text(&labels[0], &unsure), "write ?");
    assert_eq!(schema.label_from(labels, &unsure), "write ?");
    assert_eq!(schema.heading(&unsure), "write");
    let partial = item(vec![(0, Value::Name(0))]);
    assert!(!labels[0].applies(&partial) && labels[1].applies(&partial));
    assert_eq!(
        schema.label_text(&labels[0], &partial),
        "read",
        "a field the item lacks is left out"
    );
    assert_eq!(schema.label_from(labels, &partial), "read");
    assert_eq!(schema.label_from(&[], &partial), "transfer");
}
