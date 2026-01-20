use proc_macro::TokenStream;
use syn::{parse_macro_input, DeriveInput};
use quote::quote;

fn is_option(ty: &syn::Type) -> bool {
    if let syn::Type::Path(type_path) = ty {
        if let Some(segment) = type_path.path.segments.last() {
            return segment.ident == "Option";
        }
    }
    false
}

fn option_inner_type(ty: &syn::Type) -> Option<&syn::Type> {
    if let syn::Type::Path(type_path) = ty {
        if let Some(segment) = type_path.path.segments.last() {
            if segment.ident == "Option" {
                if let syn::PathArguments::AngleBracketed(args) = &segment.arguments {
                    if let Some(syn::GenericArgument::Type(inner_ty)) = args.args.first() {
                        return Some(inner_ty);
                    }
                }
            }
        }
    }
    None
}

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

    let builder_field_types = fields.iter().map(|f| {
        let ty = &f.ty;
        if let Some(inner_ty) = option_inner_type(ty) {
            quote! { ::std::option::Option<#inner_ty> }
        } else {
            quote! { ::std::option::Option<#ty> }
        }
    });

    let setters = fields.iter().map(|f| {
        let name = f.ident.as_ref().unwrap();
        let ty = &f.ty;
        if let Some(inner_ty) = option_inner_type(ty) {
            quote! {
                pub fn #name(&mut self, #name: #inner_ty) -> &mut Self {
                    self.#name = ::std::option::Option::Some(#name);
                    self
                }
            }
        } else {
            quote! {
                pub fn #name(&mut self, #name: #ty) -> &mut Self {
                    self.#name = ::std::option::Option::Some(#name);
                    self
                }
            }
        }
    });

    let build_fields = fields.iter().map(|f| {
        let name = f.ident.as_ref().unwrap();
        let ty = &f.ty;
        if is_option(ty) {
            quote! { #name: self.#name.clone() }
        } else {
            quote! {
                #name: self.#name.clone().ok_or(concat!("Field ", stringify!(#name), " is not set"))?
            }
        }
    });

    let expanded = quote! {
        struct #builder_name {
            #( #field_names: #builder_field_types, )*
        }

        impl #builder_name {
            #( #setters )*

            pub fn build(&mut self) -> ::std::result::Result<#struct_name, ::std::boxed::Box<dyn ::std::error::Error>> {
                ::std::result::Result::Ok(#struct_name {
                    #( #build_fields, )*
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
