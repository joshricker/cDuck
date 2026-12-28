fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=ui/duck.ico");
        winresource::WindowsResource::new()
            .set_icon("ui/duck.ico")
            .set("ProductName", "cDuck")
            .set("FileDescription", "cDuck · Automatic audio ducking")
            .set("OriginalFilename", "cDuck.exe")
            .set("CompanyName", "codec")
            .compile()
            .expect("Windows SDK is needed for the cDuck icon");
    }
}
