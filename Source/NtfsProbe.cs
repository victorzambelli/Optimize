using System.Buffers.Binary;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Principal;
using Microsoft.Win32.SafeHandles;

namespace Optimize;
internal static class NtfsProbe {
    internal record Result(string Volume,bool Available,string Message);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern SafeFileHandle CreateFileW(string path,uint access,uint share,IntPtr security,uint disposition,uint flags,IntPtr template);
    [DllImport("kernel32.dll",SetLastError=true)]
    static extern bool DeviceIoControl(SafeFileHandle h,uint code,byte[]? input,uint inputSize,[Out] byte[] output,uint outputSize,out uint returned,IntPtr overlapped);
    public static Result Run(string path){
        string root=Path.GetPathRoot(Path.GetFullPath(path))??"";
        if(root.Length!=3||root[1]!=':'||root[2]!='\\'||!char.IsAsciiLetter(root[0]))return new(root,false,"Selecione uma unidade local.");
        try{
            var drive=new DriveInfo(root);
            if(!drive.IsReady||!string.Equals(drive.DriveFormat,"NTFS",StringComparison.OrdinalIgnoreCase))return new(root,false,"Volume não disponível ou não NTFS.");
            using var identity=WindowsIdentity.GetCurrent();
            if(!new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator))
                return new(root,false,"A leitura direta requer uma sessão administrativa. A análise convencional continua disponível.");
            using var h=CreateFileW(@"\\.\"+root[..2],0x80000000,3,IntPtr.Zero,3,0,IntPtr.Zero);
            if(h.IsInvalid)return Error(root,"Abertura somente leitura");
            byte[] volume=new byte[256];
            if(!DeviceIoControl(h,0x00090064,null,0,volume,(uint)volume.Length,out uint returned,IntPtr.Zero))return Error(root,"Consulta NTFS");
            if(returned<96)return new(root,false,"Resposta NTFS incompleta.");
            uint segment=BinaryPrimitives.ReadUInt32LittleEndian(volume.AsSpan(48,4));
            long length=BinaryPrimitives.ReadInt64LittleEndian(volume.AsSpan(56,8));
            if(segment<256||segment>65536||length<segment)return new(root,false,"Geometria NTFS inválida ou não suportada.");
            // Query only record 0, not a volume-wide scan. No raw write or privilege modification.
            byte[] record=new byte[segment+64],input=new byte[8];
            if(!DeviceIoControl(h,0x00090068,input,8,record,(uint)record.Length,out returned,IntPtr.Zero))return Error(root,"Consulta do registro MFT 0");
            if(returned<16||returned>record.Length)return new(root,false,"Resposta do registro incompleta.");
            uint size=BinaryPrimitives.ReadUInt32LittleEndian(record.AsSpan(8,4));
            ulong reference=BinaryPrimitives.ReadUInt64LittleEndian(record.AsSpan(0,8));
            if((reference&0x0000FFFFFFFFFFFFUL)!=0||size<4||size>segment||size>returned-12||!record.AsSpan(12,4).SequenceEqual("FILE"u8))return new(root,false,"Registro MFT não reconhecido.");
            return new(root,true,$"Consulta MFT somente leitura validada: registro {segment} B, tamanho lógico da tabela {length:N0} B. Motor MFT completo ainda não habilitado.");
        }catch(Exception e){return new(root,false,e.Message);}
    }
    static Result Error(string root,string action){int code=Marshal.GetLastWin32Error();return new(root,false,$"{action}: erro {code} ({new Win32Exception(code).Message}).");}
}