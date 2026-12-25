fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icons/icon.ico");
        res.set("ProductName", "embed-ldr-packager");
        res.set("FileDescription", "embed-ldr 升级包工具");
        res.compile().expect("failed to compile Windows icon resource");
    }
}
