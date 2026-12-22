// Path, parameter type, transaction mode and handler are kept together.
macro_rules! api_routes{
    (@fresh $input:ident) => {false};
    (@fresh $input:ident, $predicate:path) => {$predicate($input)};
    (@exec $execute:ident, $request:ident) => {
        impl InvoiceRepository{
            pub async fn $execute(&self,session:InvoiceSession,req:$request)->Result<Vec<u8>>{
                let (path,write,fresh)=req.route_meta();
                let mut tx=self.request_transaction(&session,false,path,write,fresh).await?;
                let data=req.invoke(&mut tx).await?;
                tx.commit().await?;
                serde_json::to_vec(&data).map_err(|_|INVALID)
            }
        }
    };
    ($paths:ident,$request:ident,custom; $($name:ident($input:ty),$route:literal,$write:literal,$handler:path $(, $fresh:path)?);+ $(;)?)=>{
        super::api_routes::api_routes!(@body $paths,$request; $($name($input),$route,$write,$handler $(, $fresh)?);+);
    };
    ($paths:ident,$request:ident,$execute:ident; $($name:ident($input:ty),$route:literal,$write:literal,$handler:path $(, $fresh:path)?);+ $(;)?)=>{
        super::api_routes::api_routes!(@body $paths,$request; $($name($input),$route,$write,$handler $(, $fresh)?);+);
        super::api_routes::api_routes!(@exec $execute, $request);
    };
    (@body $paths:ident,$request:ident; $($name:ident($input:ty),$route:literal,$write:literal,$handler:path $(, $fresh:path)?);+ $(;)?)=>{
        pub const $paths:&[&str]=&[$(concat!("/rest/v1/rpc/",$route)),+];
        enum Endpoint{$($name($input)),+}
        pub struct $request(Endpoint);
        impl $request{
            // The release verifier uses the very same write flag as the transaction.
            pub(crate) fn requires_write(path:&str)->bool {
                match path {
                    $(concat!("/rest/v1/rpc/",$route)=>$write,)+
                    _=>unreachable!("unregistered handler"),
                }
            }
            fn route_meta(&self)->(&'static str,bool,bool){
                match &self.0{
                    $(Endpoint::$name(_input)=>(concat!("/rpc/",$route),$write,
                        super::api_routes::api_routes!(@fresh _input $(, $fresh)?)),)+
                }
            }
            pub fn parse(path:&str,body:&[u8])->Option<Self>{
                let body=if body.is_empty(){b"{}".as_slice()}else{body};
                Some(Self(match path.strip_prefix("/rest/v1/rpc/")?{
                    $($route=>Endpoint::$name(arguments(body)?),)+
                    _=>return None,
                }))
            }
            pub(super) async fn invoke(self,db:&mut sqlx::PgConnection)->Result<serde_json::Value>{
                match self.0{$(Endpoint::$name(input)=>$handler(db,input).await,)+}
            }
        }
        impl super::nested::FromCommand for $request {
            fn from_command(path:&str,args:serde_json::Value)->Option<Self>{
                Some(Self(match path.strip_prefix("/rest/v1/rpc/")?{
                    $($route=>Endpoint::$name(super::nested::decode(args)?),)+
                    _=>return None,
                }))
            }
        }
    }
}
pub(super) use api_routes;
