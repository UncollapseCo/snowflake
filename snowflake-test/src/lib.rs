mod proto_inner {
    use snowflake::marker;
    use snowflake_prost_derive::include_proto;
    marker!(TestMarker);

    include_proto!("snowflake.rs");

    // include!(concat!(env!("OUT_DIR"), "/snowflake.rs"));
}

// mod a;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use prost::Message as _;
    use proto_inner::*;
    use snowflake::{Snowflake, marker, prost_ty::BetterString};

    use super::*;

    type EmptySnowflake = Snowflake<()>;

    #[test]
    fn test_message_usage() {
        let id = EmptySnowflake::new(42).unwrap();

        let msg = proto_inner::MyMessage {
            id,
            test: "wawa".to_owned(),
            submsg: None,
        };

        // Serialize to bytes
        let bytes = msg.encode_to_vec();

        // print bytes as hex, with a space between each byte and 0 padded
        let hex = bytes
            .iter()
            .map(|b| format!("{:02X}", b))
            .collect::<Vec<_>>()
            .join(" ");
        println!("Bytes: {}", hex);

        // Deserialize
        let decoded = proto_inner::MyMessage::decode(bytes.as_slice()).unwrap();
        let decoded_id = EmptySnowflake::try_from(decoded.id).unwrap();
        assert_eq!(decoded_id.id(), 42);
    }

    #[test]
    fn test_bad_deserialize() {
        // 12 04 77 61 77 61
        // this is MyMessage conformant, except id field is missing/zero - this should fail to deserialize with an error
        let bytes = vec![0x12, 0x04, 0x77, 0x61, 0x77, 0x61];
        proto_inner::MyMessage::decode(bytes.as_slice()).expect_err("should error");
    }

    #[test]
    fn test_optional_snowflakes() {
        let op = TestOptionalMessage { optional_id: None };
        let v = op.encode_to_vec();
        let deser = TestOptionalMessage::decode(v.as_slice()).unwrap();
        assert!(deser.optional_id.is_none());
    }

    #[test]
    fn test_repeated_snowflakes() {
        let msg = TestRepeatedIdsMessage {
            ids: vec![
                Snowflake::new(2).unwrap(),
                Snowflake::new(3).unwrap(),
                Snowflake::new(4).unwrap(),
                Snowflake::new(5).unwrap(),
            ],
        };

        let v = msg.encode_to_vec();
        let deser = TestRepeatedIdsMessage::decode(v.as_slice()).unwrap();
        assert_eq!(deser.ids.len(), 4);
        for (i, id) in deser.ids.iter().enumerate() {
            assert_eq!(id.id(), i as u64 + 2);
        }
    }

    #[test]
    fn test_repeated_snowflakes_empty() {
        let msg = TestRepeatedIdsMessage { ids: vec![] };

        let v = msg.encode_to_vec();
        let deser = TestRepeatedIdsMessage::decode(v.as_slice()).unwrap();
        assert!(deser.ids.is_empty());
        assert_eq!(deser.ids.len(), 0);
    }

    #[test]
    fn test_generic() {
        let s: Snowflake<TestMarker> = Snowflake::new(5).unwrap();
        let msg = TestMarkedMessage { marked_id: s };
        println!("{:?}", msg);
    }

    #[test]
    fn test_betterstring() {
        let test = BetterString::Owned("Hello".to_owned());
        let test2 = BetterString::new_static("World");

        let s = test2.as_fake_string();

        let l = s.len();

        assert_eq!(test2.as_fake_string().len(), 5);
        assert_eq!(test2.len(), 5);

        let m = BetterStringTest {
            a: BetterString::Owned("Hello".to_owned()),
            b: Some(BetterString::new_static("World")),
            c: vec![BetterString::new_counted(Arc::from("Counted world"))],
        };

        let v = m.encode_to_vec();
        // print hex v
        let hex = v
            .iter()
            .map(|b| format!("{:02X}", b))
            .collect::<Vec<_>>()
            .join(" ");
        println!("Encoded bytes: {}", hex);
        let deser = BetterStringTest::decode(v.as_slice()).unwrap();
        assert_eq!(deser.a, BetterString::Owned("Hello".to_owned()));
        assert_eq!(deser.b, Some(BetterString::Owned("World".to_owned())));
        assert!(deser.c.first().unwrap().as_str() == "Counted world");
    }
}
