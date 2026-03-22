// In your proc-macro crate (e.g., snowflake-macro/src/lib.rs)

use proc_macro::TokenStream;
use quote::{ToTokens, quote};
use syn::{Fields, File, Item, ItemMod, ItemStruct, Meta, Path, Type, parse_macro_input};

fn replace_struct(input: &mut ItemStruct) -> bool {
    let fields = match &mut input.fields {
        Fields::Named(fields) => &mut fields.named,
        _ => {
            return false;
        } // return unchanged for tuple structs
    };

    // replace ::prost::Message derive in itemstruct with ::snowflake::Message
    input.attrs.iter_mut().for_each(|attr| {
        if let Meta::List(list) = &mut attr.meta {
            if list.path.is_ident("derive") {
                let new_tokens = list
                    .parse_args_with(|v: &syn::parse::ParseBuffer<'_>| {
                        let mut parsed_tokens = syn::punctuated::Punctuated::<
                            syn::Meta,
                            syn::Token![,],
                        >::parse_terminated(v)
                        .unwrap();

                        parsed_tokens.iter_mut().for_each(|v| {
                            if let Meta::Path(path) = v {
                                // check if path.segments is same as ::prost::Message
                                // println!("{:?}", path.segments.to_token_stream().to_string());
                                // println!("{:?}", quote! { prost::Message }.to_string());

                                if path.segments.to_token_stream().to_string()
                                    == quote! { prost::Message }.to_string()
                                {
                                    // panic!("yay");
                                    // change to snowflake::Message
                                    let snowflake_path =
                                        syn::parse2(quote! { snowflake::Message }).unwrap();
                                    *v = Meta::Path(snowflake_path);
                                }
                            }
                        });

                        Ok(parsed_tokens.into_token_stream())
                    })
                    .unwrap();

                list.tokens = new_tokens;
            }
        }
    });

    let mut transformed_any = false;

    // Transform fields
    fields.iter_mut().for_each(|field| {
        let mut snowflake_type = None;
        let mut better_string = false;

        for a in field.attrs.iter() {
            /*
            All doc comments are represented in the NameValue style with a path of
            "doc", as this is how they are processed by the compiler and by
            `macro_rules!` macros. */
            // looking for doc with @snowflake in it
            if !matches!(a.style, syn::AttrStyle::Outer) {
                continue;
            }

            if let Meta::NameValue(nv) = &a.meta {
                if nv.path.is_ident("doc") {
                    let doc = &nv.value;

                    if doc.to_token_stream().to_string().contains("@snowflake") {
                        // format is @snowflake<UserMarker>
                        // of just @snowflake, if no marker is provided and type is then ()

                        // check if its typed
                        let is_typed = doc.to_token_stream().to_string().contains("@snowflake<");

                        if !is_typed {
                            snowflake_type = Some(quote! { snowflake::DefaultMarker });
                        } else {
                            // get the type
                            let type_str = doc.to_token_stream().to_string();
                            let type_str = type_str
                                .replace(['"', ' '], "")
                                .replace("@snowflake<", "")
                                .replace(">", "")
                                .to_string();
                            // append Marker to string
                            let type_str = format!("{}Marker", type_str);
                            // parse as Path
                            let parsed = syn::parse_str::<Path>(&type_str).unwrap();
                            snowflake_type = Some(parsed.to_token_stream());
                        }

                        break;
                    }
                    else if doc.to_token_stream().to_string().contains("@better") {
                        better_string = true;
                    }
                }
            }
        }
        // eprintln!("Field: {:?} - {}", field.ident, is_snowflake);

        if let Some(snowflake_type) = snowflake_type {
            transformed_any = true;
            let mut is_optional = false;
            let mut is_repeated = false;

            // first get the tag value
            field.attrs.iter_mut().for_each(|attr| {
                if let Meta::List(list) = &mut attr.meta {
                    // println!("{}", list.tokens);
                    // list.tokens is now `message , optional , tag = "1"`
                    // parse the list

                    let tags = list
                        .parse_args_with(|f: &syn::parse::ParseBuffer<'_>| {
                            let mut parsed_tokens = syn::punctuated::Punctuated::<
                                syn::Meta,
                                syn::Token![,],
                            >::parse_separated_nonempty(
                                f
                            )
                            .unwrap();

                            let tag = parsed_tokens.iter_mut().find_map(|v| {
                                if let Meta::NameValue(nv) = v {
                                    if nv.path.is_ident("tag") {
                                        return Some(nv.value.clone());
                                    }
                                }
                                None
                            });

                            if tag.is_some() {
                                is_optional = parsed_tokens.iter().any(|v| {
                                    if let Meta::Path(path) = v {
                                        if path.segments.to_token_stream().to_string()
                                            == quote! { optional }.to_string()
                                        {
                                            return true;
                                        }
                                    }
                                    false
                                });

                                is_repeated = parsed_tokens.iter().any(|v| {
                                    if let Meta::Path(path) = v {
                                        if path.segments.to_token_stream().to_string()
                                            == quote! { repeated }.to_string()
                                        {
                                            return true;
                                        }
                                    }
                                    false
                                });

                                // find original type
                                let original_type = parsed_tokens.iter_mut().find_map(|v| {
                                    if let Meta::Path(path) = v {
                                        return Some(path.clone());
                                    }
                                    None
                                });

                                let original_type =
                                    original_type.expect("Proto field type not found");
                                // if original_type is uint64, panic
                                if original_type.to_token_stream().to_string()
                                    == quote! { uint64 }.to_string()
                                {
                                    panic!(
                                        "uint64 is not supported, use fixed64 instead - located at {}.{}",
                                        input.ident,
                                        field.ident.as_ref().unwrap()
                                    );
                                }
                            }

                            Ok(tag)
                        })
                        .unwrap();

                    if tags.is_none() {
                        return;
                    }

                    let tag = tags.unwrap();
                    // change list.tokens to be `snowflake, tag = "1"`
                    let tag = quote! { tag = #tag };
                    if is_optional {
                        list.tokens = quote! { snowflake = #snowflake_type, optional, #tag };
                    } else if is_repeated {
                        list.tokens = quote! { snowflake = #snowflake_type, repeated, #tag };
                    } else {
                        list.tokens = quote! { snowflake = #snowflake_type, #tag };
                    }
                    // println!("{}", list.tokens);
                }
            });

            // if field.ty was optional, replace with Option<Snowflake()>, else just Snowflake<()>
            // let snowflake_path = syn::parse2(quote! { snowflake::Snowflake<()> }).unwrap();
            // field.ty = Type::Path(snowflake_path);

            if is_optional {
                let snowflake_path =
                    syn::parse2(quote! { Option<snowflake::Snowflake<#snowflake_type>> }).unwrap();
                field.ty = Type::Path(snowflake_path);
            } else if is_repeated {
                let snowflake_path =
                    syn::parse2(quote! { Vec<snowflake::Snowflake<#snowflake_type>> }).unwrap();
                field.ty = Type::Path(snowflake_path);
            } else {
                let snowflake_path =
                    syn::parse2(quote! { snowflake::Snowflake<#snowflake_type> }).unwrap();
                field.ty = Type::Path(snowflake_path);
            }
        }

        if better_string {
            transformed_any = true;

            let mut is_optional = false;
            let mut is_repeated = false;
            // first get the tag value
            field.attrs.iter_mut().for_each(|attr| {
                if let Meta::List(list) = &mut attr.meta {
                    // println!("{}", list.tokens);
                    // list.tokens is now `message , optional , tag = "1"`
                    // parse the list

                    let tags = list
                        .parse_args_with(|f: &syn::parse::ParseBuffer<'_>| {
                            let mut parsed_tokens = syn::punctuated::Punctuated::<
                                syn::Meta,
                                syn::Token![,],
                            >::parse_separated_nonempty(
                                f
                            )
                            .unwrap();

                            let tag = parsed_tokens.iter_mut().find_map(|v| {
                                if let Meta::NameValue(nv) = v {
                                    if nv.path.is_ident("tag") {
                                        return Some(nv.value.clone());
                                    }
                                }
                                None
                            });

                            if tag.is_some() {
                                is_optional = parsed_tokens.iter().any(|v| {
                                    if let Meta::Path(path) = v {
                                        if path.segments.to_token_stream().to_string()
                                            == quote! { optional }.to_string()
                                        {
                                            return true;
                                        }
                                    }
                                    false
                                });

                                is_repeated = parsed_tokens.iter().any(|v| {
                                    if let Meta::Path(path) = v {
                                        if path.segments.to_token_stream().to_string()
                                            == quote! { repeated }.to_string()
                                        {
                                            return true;
                                        }
                                    }
                                    false
                                });

                                // find original type
                                let original_type = parsed_tokens.iter_mut().find_map(|v| {
                                    if let Meta::Path(path) = v {
                                        return Some(path.clone());
                                    }
                                    None
                                });

                                let original_type =
                                    original_type.expect("Proto field type not found");
                                // if original_type is uint64, panic
                                if original_type.to_token_stream().to_string()
                                    == quote! { uint64 }.to_string()
                                {
                                    panic!(
                                        "uint64 is not supported, use fixed64 instead - located at {}.{}",
                                        input.ident,
                                        field.ident.as_ref().unwrap()
                                    );
                                }
                            }

                            Ok(tag)
                        })
                        .unwrap();

                    if tags.is_none() {
                        return;
                    }

                    let tag = tags.unwrap();
                    // change list.tokens to be `snowflake, tag = "1"`
                    let tag = quote! { tag = #tag };
                    if is_optional {
                        list.tokens = quote! { betterstring, optional, #tag };
                    } else if is_repeated {
                        list.tokens = quote! { betterstring, repeated, #tag };
                    } else {
                        list.tokens = quote! { betterstring, #tag };
                    }
                    // println!("{}", list.tokens);
                }
            });

            // if field.ty was optional, replace with Option<Snowflake()>, else just Snowflake<()>
            // let snowflake_path = syn::parse2(quote! { snowflake::Snowflake<()> }).unwrap();
            // field.ty = Type::Path(snowflake_path);
            if is_optional {
                let snowflake_path =
                    syn::parse2(quote! { Option<::snowflake::prost_ty::BetterString> }).unwrap();
                field.ty = Type::Path(snowflake_path);
            } else if is_repeated {
                let snowflake_path =
                    syn::parse2(quote! { Vec<::snowflake::prost_ty::BetterString> }).unwrap();
                field.ty = Type::Path(snowflake_path);
            } else {
                let snowflake_path =
                    syn::parse2(quote! { ::snowflake::prost_ty::BetterString }).unwrap();
                field.ty = Type::Path(snowflake_path);
            }
        }
    });

    transformed_any
}

fn parse_mod(input: &mut [Item]) {
    let mut transformed_any = false;
    let mut struct_idents = Vec::new();

    // remove structs with ident Snowflake
    // input.retain(|item| {
    //     if let syn::Item::Struct(item) = item {
    //         item.ident != "Snowflake"
    //     } else {
    //         true
    //     }
    // });

    for item in input.iter_mut() {
        if let syn::Item::Struct(item) = item {
            struct_idents.push(item.ident.clone());
            transformed_any |= replace_struct(item);
            // eprintln!("Struct: {}", quote! { #item});
        }
    }

    if !transformed_any {
        // panic!(
        //     "No Snowflake fields found in the module, found structs: {}",
        //     quote! { #(#struct_idents),* }
        // );
    }
}

#[proc_macro]
pub fn replace_snowflake(input: TokenStream) -> TokenStream {
    let mut input = parse_macro_input!(input as ItemMod);

    parse_mod(&mut input.content.as_mut().unwrap().1);

    TokenStream::from(quote! {
        #input
    })
}

#[proc_macro]
pub fn include_proto(input: TokenStream) -> TokenStream {
    // parse as string literal
    let path = syn::parse_macro_input!(input as syn::LitStr);
    // read file under concat!(env!("OUT_DIR"), "/<input>")
    let path = format!("{}/{}", std::env::var("OUT_DIR").unwrap(), path.value());
    let path = std::path::Path::new(&path);

    // read file as token stream
    let content = std::fs::read_to_string(path).unwrap();

    // println!("{}", content);
    let stream = syn::parse_str::<proc_macro2::TokenStream>(&content).unwrap();

    // parse as a flat file
    let mut module = syn::parse2::<File>(stream).unwrap();
    parse_mod(&mut module.items);

    let s = TokenStream::from(quote! {
        #module
    });

    // write back to file but put _parsed before the extension
    let new_path = path.with_file_name(format!(
        "{}_parsed.{}",
        path.file_stem().unwrap().to_str().unwrap(),
        path.extension().unwrap().to_str().unwrap()
    ));
    let mut f = std::fs::File::create(new_path.clone()).unwrap();
    use std::io::Write;
    write!(f, "{}", s).unwrap();

    // println!("{}", s);
    s
}

mod test {
    #[test]
    fn test_expand() {
        let code = r#"
        mod wawa {
        // This file is @generated by prost-build.
        #[allow(clippy::derive_partial_eq_without_eq)]
        #[derive(Clone, PartialEq, ::prost::Message)]
        pub struct Snowflake {
            #[prost(uint64, tag = "1")]
            pub value: u64,
        }
        #[allow(clippy::derive_partial_eq_without_eq)]
        #[derive(Clone, PartialEq, ::prost::Message)]
        pub struct MyMessage {
            #[prost(message, optional, tag = "1")]
            pub id: ::core::option::Option<Snowflake>,
            #[prost(string, tag = "2")]
            pub test: ::prost::alloc::string::String,
            #[prost(message, optional, tag = "3")]
            pub submsg: ::core::option::Option<Submsg>,
        }
        #[allow(clippy::derive_partial_eq_without_eq)]
        #[derive(Clone, PartialEq, ::prost::Message)]
        pub struct Submsg {
            #[prost(string, tag = "1")]
            pub sub: ::prost::alloc::string::String,
        }

    }
    
    "#;

        let mut stream = syn::parse_str::<syn::ItemMod>(code).unwrap();
        super::parse_mod(&mut stream.content.as_mut().unwrap().1);

        // print result
        println!("{}", quote::quote!(#stream));
    }

    #[test]
    fn test_expand_optional() {
        let code = r#"
        mod wawa {
            // This file is @generated by prost-build.
            #[allow(clippy::derive_partial_eq_without_eq)]
            #[derive(Clone, PartialEq, ::prost::Message)]
            pub struct MyMessage {
                ///
                /// @snowflake
                #[prost(fixed64, tag = "1")]
                pub id: u64,
                #[prost(string, tag = "2")]
                pub test: ::prost::alloc::string::String,
                /// @required
                #[prost(message, optional, tag = "3")]
                pub submsg: ::core::option::Option<Submsg>,
            }
            #[allow(clippy::derive_partial_eq_without_eq)]
            #[derive(Clone, PartialEq, ::prost::Message)]
            pub struct Submsg {
                #[prost(string, tag = "1")]
                pub sub: ::prost::alloc::string::String,
            }
            #[allow(clippy::derive_partial_eq_without_eq)]
            #[derive(Clone, PartialEq, ::prost::Message)]
            pub struct TestOptionalMessage {
                /// @snowflake
                #[prost(fixed64, optional, tag = "1")]
                pub optional_id: ::core::option::Option<u64>,
            }
        }
        "#;

        let mut stream = syn::parse_str::<syn::ItemMod>(code).unwrap();
        super::parse_mod(&mut stream.content.as_mut().unwrap().1);

        // print result
        println!("{}", quote::quote!(#stream));
    }

    #[test]
    fn test_expand_repeated() {
        let code = r#"
        mod wawa {
            #[allow(clippy::derive_partial_eq_without_eq)]
            #[derive(Clone, PartialEq, ::prost::Message)]
            pub struct TestOptionalMessage {
                /// @snowflake
                #[prost(fixed64, repeated, tag = "1")]
                pub ids: ::core::vec::Vec<u64>,
            }
        }
        "#;

        let mut stream = syn::parse_str::<syn::ItemMod>(code).unwrap();
        super::parse_mod(&mut stream.content.as_mut().unwrap().1);

        // print result
        println!("{}", quote::quote!(#stream));
    }

    #[test]
    fn test_betterstring() {
        let code = r#"
        mod wawa {
            #[derive(Clone, PartialEq, snowflake :: Message)] pub struct Lol
            {
                #[doc = " @better"] #[prost(string, tag = "1")] pub a : snowflake ::
                prost_ty :: BetterString,
            }
        }
        "#;

        let mut stream = syn::parse_str::<syn::ItemMod>(code).unwrap();
        super::parse_mod(&mut stream.content.as_mut().unwrap().1);

        // print result
        println!("{}", quote::quote!(#stream));
    }
}
