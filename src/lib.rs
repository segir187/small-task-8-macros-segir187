use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, DeriveInput};

fn is_type(ty: &syn::Type, type_name: &str) -> bool {
    if let syn::Type::Path(type_path) = ty {
        if let Some(segment) = type_path.path.segments.last() {
            return segment.ident == type_name;
        }
    }
    false
}

fn is_option(ty: &syn::Type) -> bool {
    is_type(ty, "Option")
}

fn unwrap_inner_type<'a>(ty: &'a syn::Type, type_name: &str) -> Option<&'a syn::Type> {
    let type_path = match ty {
        syn::Type::Path(type_path) => type_path,
        _ => return None,
    };
    let segment = type_path.path.segments.last()?;
    if segment.ident != type_name {
        return None;
    }
    let args = match &segment.arguments {
        syn::PathArguments::AngleBracketed(args) => args,
        _ => return None,
    };
    match args.args.first() {
        Some(syn::GenericArgument::Type(inner_ty)) => Some(inner_ty),
        _ => None,
    }
}

fn option_inner_type(ty: &syn::Type) -> Option<&syn::Type> {
    unwrap_inner_type(ty, "Option")
}

fn vec_inner_type(ty: &syn::Type) -> Option<&syn::Type> {
    unwrap_inner_type(ty, "Vec")
}

// Check if type is Vec<_> or Option<Vec<_>>
fn is_vec(ty: &syn::Type) -> bool {
    if let Some(inner_ty) = option_inner_type(ty) {
        is_type(inner_ty, "Vec")
    } else {
        is_type(ty, "Vec")
    }
}

fn each_name(field: &syn::Field) -> Option<syn::Ident> {
    if !is_vec(&field.ty) {
        return None;
    }
    for attr in &field.attrs {
        if !attr.path.is_ident("builder") {
            continue;
        }
        let meta_list = match attr.parse_meta() {
            Ok(syn::Meta::List(list)) => list,
            _ => continue,
        };
        for nested in meta_list.nested.iter() {
            let nv = match nested {
                syn::NestedMeta::Meta(syn::Meta::NameValue(nv)) => nv,
                _ => continue,
            };
            if !nv.path.is_ident("each") {
                continue;
            }
            let lit_str = match &nv.lit {
                syn::Lit::Str(lit_str) => lit_str,
                _ => continue,
            };
            return Some(syn::Ident::new(&lit_str.value(), lit_str.span()));
        }
    }
    None
}

fn validate_builder_attributes(
    fields: &syn::punctuated::Punctuated<syn::Field, syn::token::Comma>,
) -> Result<(), syn::Error> {
    for field in fields {
        let mut each_count = 0;
        for attr in &field.attrs {
            if !attr.path.is_ident("builder") {
                continue;
            }
            let meta_list = match attr.parse_meta() {
                Ok(syn::Meta::List(list)) => list,
                _ => return Err(syn::Error::new_spanned(attr, "malformed builder attribute")),
            };
            for nested in meta_list.nested.iter() {
                if let syn::NestedMeta::Meta(syn::Meta::NameValue(nv)) = nested {
                    if nv.path.is_ident("each") {
                        each_count += 1;
                        if each_count > 1 {
                            return Err(syn::Error::new_spanned(
                                attr,
                                "duplicate builder(each) attribute",
                            ));
                        }
                        if !matches!(&nv.lit, syn::Lit::Str(_)) {
                            return Err(syn::Error::new_spanned(
                                &nv.lit,
                                "builder(each) value must be a string literal",
                            ));
                        }
                    } else {
                        return Err(syn::Error::new_spanned(
                            &meta_list,
                            "expected `builder(each = \"...\")`",
                        ));
                    }
                } else {
                    return Err(syn::Error::new_spanned(
                        &meta_list,
                        "expected `builder(each = \"...\")`",
                    ));
                }
            }
        }
    }
    Ok(())
}

fn extract_fields(
    ast: &DeriveInput,
) -> Result<&syn::punctuated::Punctuated<syn::Field, syn::token::Comma>, TokenStream> {
    match &ast.data {
        syn::Data::Struct(data) => match &data.fields {
            syn::Fields::Named(fields) => Ok(&fields.named),
            _ => Err(syn::Error::new_spanned(
                ast,
                "Builder only supports structs with named fields",
            )
            .to_compile_error()
            .into()),
        },
        _ => Err(syn::Error::new_spanned(ast, "Only structs are supported")
            .to_compile_error()
            .into()),
    }
}

fn make_builder_struct(
    builder_name: &syn::Ident,
    fields: &syn::punctuated::Punctuated<syn::Field, syn::token::Comma>,
) -> proc_macro2::TokenStream {
    let field_defs = fields.iter().map(|f| {
        let name = f.ident.as_ref().unwrap();
        let ty = &f.ty;
        let builder_ty = if let Some(inner_ty) = option_inner_type(ty) {
            quote! { ::std::option::Option<#inner_ty> }
        } else {
            quote! { ::std::option::Option<#ty> }
        };
        quote! { #name: #builder_ty }
    });
    quote! {
        struct #builder_name {
            #( #field_defs, )*
        }
    }
}

fn make_builder_setters(
    fields: &syn::punctuated::Punctuated<syn::Field, syn::token::Comma>,
) -> proc_macro2::TokenStream {
    let setters = fields.iter().map(|f| {
        let name = f.ident.as_ref().unwrap();
        let ty = &f.ty;
        let mut arg_ty = ty;
        if let Some(inner_ty) = option_inner_type(ty) {
            arg_ty = inner_ty;
        }
        if let Some(each_name) = each_name(f) {
            // Each name can only exist if the field is a Vec
            let each_arg_ty = vec_inner_type(arg_ty).unwrap();
            if each_name == *name {
                quote! {
                    pub fn #each_name(&mut self, #each_name: #each_arg_ty) -> &mut Self {
                        if let ::std::option::Option::Some(ref mut vec) = self.#name {
                            vec.push(#each_name);
                        } else {
                            self.#name = ::std::option::Option::Some(vec![#each_name]);
                        }
                        self
                    }
                }
            } else {
                quote! {
                    pub fn #each_name(&mut self, #each_name: #each_arg_ty) -> &mut Self {
                        if let ::std::option::Option::Some(ref mut vec) = self.#name {
                            vec.push(#each_name);
                        } else {
                            self.#name = ::std::option::Option::Some(vec![#each_name]);
                        }
                        self
                    }

                    pub fn #name(&mut self, #name: #arg_ty) -> &mut Self {
                        self.#name = ::std::option::Option::Some(#name);
                        self
                    }
                }
            }
        } else {
            quote! {
                pub fn #name(&mut self, #name: #arg_ty) -> &mut Self {
                    self.#name = ::std::option::Option::Some(#name);
                    self
                }
            }
        }
    });
    quote! { #( #setters )* }
}

fn make_build_func(
    struct_name: &syn::Ident,
    fields: &syn::punctuated::Punctuated<syn::Field, syn::token::Comma>,
) -> proc_macro2::TokenStream {
    let build_fields = fields.iter().map(|f| {
        let name = f.ident.as_ref().unwrap();
        let ty = &f.ty;
        if is_option(ty) {
            quote! { #name: self.#name.clone() }
        } else if is_vec(ty) && each_name(f).is_some() {
            quote! { #name: self.#name.clone().unwrap_or(::std::vec::Vec::new()) }
        } else {
            quote! { #name: self.#name.clone().ok_or(concat!("Field ", stringify!(#name), " is not set"))? }
        }
    });

    quote! {
        pub fn build(&mut self) -> ::std::result::Result<#struct_name, ::std::boxed::Box<dyn ::std::error::Error>> {
            ::std::result::Result::Ok(#struct_name {
                #( #build_fields, )*
            })
        }
    }
}

fn make_builder_func(
    builder_name: &syn::Ident,
    fields: &syn::punctuated::Punctuated<syn::Field, syn::token::Comma>,
) -> proc_macro2::TokenStream {
    let field_names: Vec<_> = fields.iter().map(|f| f.ident.as_ref().unwrap()).collect();

    quote! {
        pub fn builder() -> #builder_name {
            #builder_name {
                #( #field_names: ::std::option::Option::None, )*
            }
        }
    }
}

#[proc_macro_derive(Builder, attributes(builder))]
pub fn derive(input: TokenStream) -> TokenStream {
    let ast = parse_macro_input!(input as DeriveInput);

    let struct_name = &ast.ident;
    let builder_name = syn::Ident::new(&format!("{}Builder", struct_name), struct_name.span());

    let fields = match extract_fields(&ast) {
        Ok(f) => f,
        Err(e) => return e,
    };

    if let Err(e) = validate_builder_attributes(fields) {
        return e.to_compile_error().into();
    }

    let builder_struct = make_builder_struct(&builder_name, fields);
    let setters = make_builder_setters(fields);
    let build_func = make_build_func(struct_name, fields);
    let builder_func = make_builder_func(&builder_name, fields);

    let expanded = quote! {
        #builder_struct
        impl #builder_name {
            #setters
            #build_func
        }
        impl #struct_name {
            #builder_func
        }
    };

    expanded.into()
}
