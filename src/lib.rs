use proc_macro::TokenStream;
use syn::{parse_macro_input, DeriveInput};
use quote::quote;

#[proc_macro_derive(Builder)]
pub fn derive(input: TokenStream) -> TokenStream {
    let ast = parse_macro_input!(input as DeriveInput);

    let struct_name = &ast.ident;
    let builder_name = syn::Ident::new(&format!("{}Builder", struct_name), struct_name.span());

    let fields = match &ast.data {
        syn::Data::Struct(data) => {
            match &data.fields {
                syn::Fields::Named(fields) => &fields.named,
                _ => {
                    return syn::Error::new_spanned(&ast, "Builder only supports structs with named fields")
                        .to_compile_error()
                        .into();
                }
            }
        }
        _ => {
            return syn::Error::new_spanned(&ast, "Only structs are supported")
                .to_compile_error()
                .into();
        }
    };

    let field_names: Vec<_> = fields.iter().map(|f| f.ident.as_ref().unwrap()).collect();
    let field_types: Vec<_> = fields.iter().map(|f| &f.ty).collect();

    let expanded = quote! {
        struct #builder_name {
            #( #field_names: ::std::option::Option<#field_types>, )*
        }

        impl #builder_name {
            #(
                pub fn #field_names(&mut self, #field_names: #field_types) -> &mut Self {
                    self.#field_names = ::std::option::Option::Some(#field_names);
                    self
                }
            )*

            pub fn build(&mut self) -> ::std::result::Result<#struct_name, ::std::boxed::Box<dyn ::std::error::Error>> {
                ::std::result::Result::Ok(#struct_name {
                    #( #field_names: self.#field_names.clone().ok_or("Field not set")?, )*
                })
            }
        }

        impl #struct_name {
            pub fn builder() -> #builder_name {
                #builder_name {
                    #( #field_names: ::std::option::Option::None, )*
                }
            }
        }
    };

    expanded.into()
}
