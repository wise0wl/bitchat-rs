/// Simple BLE test to verify permissions and adapter access
use btleplug::api::{Central, Manager as _};
use btleplug::platform::Manager;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("🔧 Testing BLE adapter access...");
    
    // Get the Bluetooth adapter
    match Manager::new().await {
        Ok(manager) => {
            println!("✅ BLE Manager created");
            
            match manager.adapters().await {
                Ok(adapters) => {
                    println!("✅ Found {} adapter(s)", adapters.len());
                    
                    if adapters.is_empty() {
                        println!("⚠️  No Bluetooth adapters found!");
                        println!("    - Check if Bluetooth is enabled in System Preferences");
                        println!("    - macOS may require Bluetooth permissions");
                    } else {
                        for (i, adapter) in adapters.iter().enumerate() {
                            match adapter.adapter_info().await {
                                Ok(info) => println!("  Adapter {}: {:?}", i, info),
                                Err(e) => println!("  Adapter {}: Error getting info: {}", i, e),
                            }
                        }
                    }
                }
                Err(e) => {
                    println!("❌ Error getting adapters: {}", e);
                    println!("    This usually means permissions are not granted");
                }
            }
        }
        Err(e) => {
            println!("❌ Error creating BLE Manager: {}", e);
        }
    }
    
    println!("\n📋 macOS Bluetooth Permissions:");
    println!("   System Settings → Privacy & Security → Bluetooth");
    println!("   Make sure 'Terminal' or your IDE has Bluetooth access");
    
    Ok(())
}
