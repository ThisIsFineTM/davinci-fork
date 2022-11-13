/*
 * a = load_isis3("/u/ddoerres/work/Project/themis_dbtools/themis_dbtools/trunk/makerdr/I01001001.cub")
 * b = load_isis3("/local/cube/SE_500K_0_0_SIMP.cub")
 * c = load_isis3("/local/cube/ESP_038117_1385_RED.cub")             <-- This is the really big cube
 * d = load_isis3("/u/cedwards/davinci_test/I01001001.lev1.cub")
 * e = load_isis3("/local/cube/32bit_msb_float.cub")
 *
 */

/*
 * drd
 *
 * 13 April--replaced long long by size_t
 * look for "drd history"
 * Total seven places
 * to bring history back in line
 * rather than separate
 */

/*
 * drd
 *
 * Bug 2171 - Davinci did not have a native method to write out ISIS3 files
 * This bug fixes that.
 * Made changes to the header files func.h and ff.h.
 * Added write_isis3() and write_ISIS3() to dvio_isis3.c (this file)
 * This initial version has minimal header information. BandSequential and Tile
 * are supported.  Both lsb and msb are supported
 * Thanks to size_t types, structures larger than can be accommodated by 32 bit
 * variables ARE possible
 */


// #define or #undef
////////////////////////////////////////////////////////////////////////////
////////////////////////////////////////////////////////////////////////////
#undef PRINTINPUT
////////////////////////////////////////////////////////////////////////////
////////////////////////////////////////////////////////////////////////////

#include "isis3Include.h"

#include "dvio.h"

#include <string.h>
#include <stdlib.h>
#include <errno.h>
#include <ctype.h>
#include <libgen.h>

#include <sys/stat.h>

#define _FILE_OFFSET_BITS 64

#define MIN(x,y) ((x)<(y)? (x): (y))
#define MAX(x,y) ((x)>(y)? (x): (y))

#define ISIS3_OBJ_TYPE_KEY "__obj_type"
#define ISIS3_STRUCT_TYPE_KEY "isis_struct_type"

// duplicate string in an (automatic) stack variable
#define strdupa(s) strcpy((char *)alloca(strlen(s)+1),(s))

static const char *ISIS3_KNOWN_OBJECTS[] = {
	"IsisCube",
	"Core",
	"Label",
	"History",
	"Table",
	"OriginalLabel"
};

static Var *do_loadISIS3(vfuncptr func, char *filename, int read_data, int use_names,
		int use_units, int include_tables, int include_original_label, int mimic_io_module);
static Var *do_writeISIS3(Var *obj, char *ISIS3_filename, char *bsqTile, int valTs, int valTl);

static Var *traverseIsis3Lbl(const char *lbl_file_name, FILE *fp, Var *root, int use_names, int use_units, int read_data, const char *path, int *line_num, long file_limit);
static void findIsis3ObjsByType(Var *objRoot, const char *objType, Var ***found, char ***foundNames, Var ***foundParents, int *nFound);
static int findFirstIsis3ObjByType(Var *objRoot, const char *objType, Var **found, char **foundName, Var **foundParent);
static int writeIsis3Lbl(Var *root, FILE *fp);
iom_edf iomConvertIsis3Type(const char *type, const char *byteOrder);
static int updateKwIntValInObj(Var *root, const char *objType, const char *kwName, const int newKwVal);
static int updateKwDblValInObj(Var *root, const char *objType, const char *kwName, const double newKwVal);
static int undoReorgIsis3HistoryObj(Var *root);

static char get_keyword_datatype(char *value, char *name);
static void add_converted_to_struct(Var *dv_struct, char * name, char * value);
static int stringFinder(FILE *fp);
static int cNameMaker(char *inputString);
static int getCubeParams(FILE *fp);
static int writeCube(FILE *fp, minIsisInfo *isisinfo, unsigned char *data);
static char inputString[2048];
static char continuationString[2048];
static char string1[200], string2[200], string3[200], string4[200];
static char string1_2[80], string2_2[80], string3_2[80], string4_2[80];
static char interString[80];

static int StartByte = 1;
static int Format = 1;
static size_t Samples = 1;
static size_t Lines = 1;
static size_t totalBands = 1;
static size_t sampleSize = 1;   // "Type"
static int ByteOrder = 1;
static double Base = 0.0;
static double Multiplier = 1.0;

static size_t tileSize = 1;
static size_t TileSamples = 1;
static size_t TileLines = 1;

static size_t subTileSize = 1;
static size_t tiles = 1;
static size_t row = 1;
static size_t Row = 1;
static size_t Bands = 1;
static size_t tilesPerRow = 1;
static size_t subTileSamples = 1;
static size_t totalRows = 1;
static size_t subTileLines = 1;

static char cubeStub[][160] = {
		{ "Object = IsisCube" },                // 00
		{ "  Object = Core" },                  // 01
		{ "    StartByte   = " },               // 02 65537
		{ "    Format      = " },               // 03 Tile or BSQ
		{ "    TileSamples = " },               // 04
		{ "    TileLines   = " },               // 05
		{ "" },                                 // 06
		{ "    Group = Dimensions" },           // 07
		{ "      Samples = " },                 // 08
		{ "      Lines   = " },                 // 09
		{ "      Bands   = " },                 // 10
		{ "    End_Group" },                    // 11
		{ "" },                                 // 12
		{ "    Group = Pixels" },               // 13
		{ "      Type       = " },              // 14
		{ "      ByteOrder  = " },              // 15 Lsb, Msb -- be careful of this if it is NOT Lsb
		{ "      Base       = " },              // 16 0.0
		{ "      Multiplier = " },              // 17 1.0
		{ "    End_Group" },                    // 18
		{ "  End_Object" },                     // 19
		{ "End_Object" },                       // 20
		{ "" },                                 // 21
		{ "Object = Label" },                   // 22
		{ "  Bytes = " },                       // 23 65536
		{ "End_Object" },                       // 24
		{ "End" }                               // 25
		};
/*

 Group = BandBin
 Name = Gray
 End_Group
 End
 };
 */

#ifdef PRINTINPUT
static int countFix = 32;
#endif

/*
 * a = load_isis3("/u/ddoerres/work/Project/themis_dbtools/themis_dbtools/trunk/makerdr/I01001001.cub")
 * write_isis3(a, "Cow", force = 1)
 * b = load_isis3("Cow")
 * write_isis3(b, "Cow", force = 1)
 * b = load_isis3("Cow")
 * write_isis3(b, "Cow", force = 1, "bsQ", valTs=320, valTl=449) // Note that valTs and valTl are ignored
 * b = load_isis3("Cow")
 * write_isis3(b, "Cow", force = 1, "tiLE", valTs=320, valTl=449)
 * b = load_isis3("Cow")
 * write_isis3(b, "Cow", force = 1, "TiLe", valTs=160, valTl=449)
 * b = load_isis3("Cow")
 * write_isis3(a, "Cow", force = 1, "TiLe", valTs=133, valTl=111)
 *
 */

Var *WriteISIS3(vfuncptr func, Var * arg)   // drd proto for this is in func.h
{
	Var *obj = NULL;
	char *filename = NULL;
	int force = 0;
	char *bsqTile;
	char bsqTileBuffer[80];
	int ts = -1;
	int tl = -1;

	static char bsqItem[] = "BandSequential";
	static char tileItem[] = "Tile";
	static char nothing[] = "nothing";

	bsqTile = &nothing[0];

	if (arg == NULL) {
		parse_error(
				"No parameter list supplied--must supply at least an ISIS3 object and file name.\n");
		return (NULL);
	}

	Alist alist[7];
	alist[0] = make_alist("obj", ID_UNK, NULL, &obj);
	alist[1] = make_alist("filename", ID_STRING, NULL, &filename);
	alist[2] = make_alist("force", INT, NULL, &force);
	alist[3] = make_alist("bsqTile", ID_STRING, NULL, &bsqTile);
	alist[4] = make_alist("valTs", INT, NULL, &ts);
	alist[5] = make_alist("valTl", INT, NULL, &tl);
	alist[6].name = NULL;

	if (parse_args(func, arg, alist) == 0) {
		parse_error(
				"No useful command line, should have: ISIS3object, \"filename\", [force=0,1], [[\"BSQ\",\"Tile\"], [valTs=value], [valTl=value]]");
		return NULL;
	}

	if (obj == NULL) {
		parse_error("No ISIS3 object specified.");
		return NULL;
	}

	if (filename == NULL) {
		parse_error("No filename specified.");
		return NULL;
	}

	if (!force && access(filename, F_OK) == 0) {
		parse_error("%s: File %s already exists.", func->name, filename);
		return (NULL);
	}

	if ((V_TYPE(obj) == ID_STRUCT)) {
		int i;
		strcpy(bsqTileBuffer, bsqTile);
		for(i = 0; i < strlen(bsqTile) ; i ++) {
			bsqTileBuffer[i] = toupper(bsqTileBuffer[i]);
		}
		if( strcmp("BSQ", bsqTileBuffer) == 0) {
			strcpy(bsqTileBuffer, bsqItem);
			/*
			 * If we are BSQ, we are NOT tiled
			 * so set these to negative
			 */
			ts=-1;
			tl=-1;
		}
		/*
		 * If we are Tiled, we must have
		 * positive ts and positive tl
		 */
		if( strcmp("TILE", bsqTileBuffer) == 0) {
			if( (ts < 0) || (tl < 0) ) {
				strcpy(bsqTileBuffer, bsqItem);
				ts=-1;
				ts=-1;
			}
			else {
				strcpy(bsqTileBuffer, tileItem);
			}
		}
		bsqTile = bsqTileBuffer;
		return (do_writeISIS3(obj, filename, bsqTile, ts, tl));
	} else {
		printf("V_Type(obj)=%d\n", V_TYPE(obj));
		parse_error(
				"You have submitted an invalid object to be written out as an ISIS3 file");
		return NULL;
	}
}

Var* do_writeISIS3Old(Var *obj, char *ISIS3_filename, char *bsqTile, int valTs, int valTl) {
	int count;
	int writeResult = 1;
	int i, j;
	char *name;
	char buffer[160];
	unsigned char *ISIS3label = NULL;
	unsigned char *isis3Data = NULL;

	size_t allData = 0;

	Var *objIsisCube = NULL;
	Var *objCore = NULL;
	Var *objDimensions = NULL;
	Var *objPixels = NULL;
	Var *objLabel = NULL;
	Var *objTemp = NULL;

	FILE *fp;

    minIsisInfo isisinfo; // in isis3Include.h

	if ((fp = fopen(ISIS3_filename, "wb")) == NULL) {
		fprintf(stderr, "Unable to open file: %s\n", ISIS3_filename);
		return NULL;
	}

	i = find_struct(obj, "IsisCube", &objIsisCube);

	if (i >= 0) {
		i = find_struct(objIsisCube, "Core", &objCore);
	} else {
		fprintf(stderr, "Object is not an ISIS3 cube\n");
		return NULL;
	}


    if (i >= 0) {

    	// in case these are not there, default
    	isisinfo.TileSamples = valTs;
    	isisinfo.TileLines = valTl;

    	count = get_struct_count(objCore);
    	for (j = 0; j < count; j++) {
			get_struct_element(objCore, j, &name, &objTemp);

			if (strcmp("StartByte", name) == 0) {
				isisinfo.StartByte = ((int *) V_DATA(objTemp))[0];
				//printf("StartByte is %d\n", isisinfo.StartByte);
			}

			else if (strcmp("Format", name) == 0) {
           	    if(strcmp(bsqTile, "NOTHING") == 0) {
           	    	isisinfo.Format = V_STRING(objTemp);
           	    }
           	    else {
           	    	isisinfo.Format = bsqTile;
           	    }
           		//printf("Format is %s\n", isisinfo.Format);
           	}

			else if (strcmp("TileSamples", name) == 0) {
				if( (isisinfo.TileSamples < 0) &&
					strcmp (isisinfo.Format, "Tile") == 0) {

					isisinfo.TileSamples = ((int *) V_DATA(objTemp))[0];
					//printf("TileSamples is %d\n", isisinfo.TileSamples);
				}
			}

			else if (strcmp("TileLines", name) == 0) {
				if( (isisinfo.TileLines < 0) &&
					strcmp (isisinfo.Format, "Tile") == 0) {

					isisinfo.TileLines = ((int *) V_DATA(objTemp))[0];
					//printf("TileLines is %d\n", isisinfo.TileLines);
				}
			}
		}
    }

	if (i >= 0) {
		i = find_struct(objCore, "Dimensions", &objDimensions);
		if (i >= 0) {
			count = get_struct_count(objDimensions);
			for (j = 0; j < count; j++) {

				get_struct_element(objDimensions, j, &name, &objTemp);

				if (strcmp("Samples", name) == 0) {
					isisinfo.Samples = ((int *) V_DATA(objTemp))[0];
					//printf("Samples is %d\n", isisinfo.Samples);
				}
				else if (strcmp("Lines", name) == 0) {
					isisinfo.Lines = ((int *) V_DATA(objTemp))[0];
					//printf("Lines is %d\n", isisinfo.Lines);
				}
				else if (strcmp("Bands", name) == 0) {
					isisinfo.Bands = ((int *) V_DATA(objTemp))[0];
					//printf("Bands is %d\n", isisinfo.Bands);
				}
			}
		}
	}

	if (i >= 0) {
		i = find_struct(objCore, "Pixels", &objPixels);
		if (i >= 0) {
			count = get_struct_count(objPixels);
			for (j = 0; j < count; j++) {
				get_struct_element(objPixels, j, &name, &objTemp);

				if (strcmp("Type", name) == 0) {
					isisinfo.Type = V_STRING(objTemp);
					//printf("Type is %s\n", isisinfo.Type);
				}
				else if (strcmp("ByteOrder", name) == 0) {
					isisinfo.ByteOrder = V_STRING(objTemp);
					//printf("ByteOrder is %s\n", isisinfo.ByteOrder);
				}
				else if (strcmp("Base", name) == 0) {
					isisinfo.Base = ((double *) V_DATA(objTemp))[0];
					//printf("Base is %.1f\n", isisinfo.Base);
				}
				else if (strcmp("Multiplier", name) == 0) {
					isisinfo.Multiplier = ((double *) V_DATA(objTemp))[0];
					//printf("Multiplier is %.1f\n", isisinfo.Multiplier);
				}
			}
		}
	}

	if (i >= 0) {
		i = find_struct(objIsisCube, "Label", &objLabel);
		if (i >= 0) {
			count = get_struct_count(objLabel);
			for (j = 0; j < count; j++) {
				get_struct_element(objLabel, j, &name, &objTemp);

				if (strcmp("Bytes", name) == 0) {
					isisinfo.Bytes = ((int *) V_DATA(objTemp))[0];
					//printf("Bytes is %d\n", isisinfo.Bytes);
				}
			}
		}
	}


	if (i >= 0) {
		ISIS3label = (unsigned char *)calloc(0x10000, sizeof(unsigned char));
		if(ISIS3label == NULL) {
			fprintf(stderr, "Could not allocate space for building label");
			return NULL;
		}

        strcpy(ISIS3label, &cubeStub[0][0]);                            //  { "Object = IsisCube" },                // 00
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[1][0]);                            //  { "  Object = Core" },                  // 01
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[2][0]);                            //  { "    StartByte   = " },               // 02
		sprintf(buffer, "%d\n", isisinfo.StartByte);
		strcat(ISIS3label, buffer);

		strcat(ISIS3label, &cubeStub[3][0]);                            //  { "    Format      = " },               // 03
		sprintf(buffer, "%s\n", isisinfo.Format);
		strcat(ISIS3label, buffer);

         /*
          * We must be Tile Format or
          * these don't occur
          */

		if(strcmp(isisinfo.Format, "Tile") == 0) {

			strcat(ISIS3label, &cubeStub[4][0]);                    //  { "    TileSamples = " },               // 04
			sprintf(buffer, "%d\n", isisinfo.TileSamples);
			strcat(ISIS3label, buffer);

			strcat(ISIS3label, &cubeStub[5][0]);                    //  { "    TileLines = " },                 // 05
			sprintf(buffer, "%d\n", isisinfo.TileLines);
			strcat(ISIS3label, buffer);
		}


		strcat(ISIS3label, &cubeStub[6][0]);                            //  { "" }                                  // 06
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[7][0]);                            //  { "    Group = Dimensions" },           // 07
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[8][0]);                            //  { "      Samples = " },                 // 08
		sprintf(buffer, "%d\n", isisinfo.Samples);
		strcat(ISIS3label, buffer);

		strcat(ISIS3label, &cubeStub[9][0]);                            //  { "      Lines   = " },                 // 09
		sprintf(buffer, "%d\n", isisinfo.Lines);
		strcat(ISIS3label, buffer);

		strcat(ISIS3label, &cubeStub[10][0]);                           //  { "      Bands   = " },                 // 10
		sprintf(buffer, "%d\n", isisinfo.Bands);
		strcat(ISIS3label, buffer);

		strcat(ISIS3label, &cubeStub[11][0]);                            //  { "    End_Group" },                   // 11
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[12][0]);                            //  { "" }                                 // 12
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[13][0]);                            //  { "    Group = Pixels" },              // 13
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[14][0]);                            //  { "      Type       = " },             // 14
		sprintf(buffer, "%s\n", isisinfo.Type);
		strcat(ISIS3label, buffer);

		strcat(ISIS3label, &cubeStub[15][0]);                            //  { "      ByteOrder  = " },             // 15 Lsb, Msb
		sprintf(buffer, "%s\n", isisinfo.ByteOrder);
		strcat(ISIS3label, buffer);

		strcat(ISIS3label, &cubeStub[16][0]);                            //  { "      Base       = " },             // 16 0.0
		sprintf(buffer, "%.1f\n", isisinfo.Base);
		strcat(ISIS3label, buffer);

		strcat(ISIS3label, &cubeStub[17][0]);                            //  { "      Multiplier = " },             // 17 1.0
		sprintf(buffer, "%.1f\n", isisinfo.Multiplier);
		strcat(ISIS3label, buffer);

		strcat(ISIS3label, &cubeStub[18][0]);                            //  { "    End_Group" },                   // 18
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[19][0]);                            //  { "  End_Object" },                    // 19
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[20][0]);                            //  { "End_Object" },                      // 20
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[21][0]);                            //  { "" }                                 // 21
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[22][0]);                            //  { "Object = Label" },                  // 22
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[23][0]);                            //  { "  Bytes = " },                      // 23 65536
		sprintf(buffer, "%d\n", isisinfo.Bytes);
		strcat(ISIS3label, buffer);

		strcat(ISIS3label, &cubeStub[24][0]);                            //  { "End_Object" },                      // 24
		strcat(ISIS3label, "\n");

		strcat(ISIS3label, &cubeStub[25][0]);                            //  { "End" },                             // 25
		strcat(ISIS3label, "\n");


		fwrite(ISIS3label, 0x10000, 1, fp);

		// fprintf(stdout, "\n\n%s", ISIS3label);
		// fflush(stdout);

        free(ISIS3label);

        get_struct_element(obj, 0, &name, &objTemp);

        isis3Data = (unsigned char *) V_DATA(objTemp);

        writeResult = writeCube(fp, &isisinfo, isis3Data);

        fclose(fp);

	}
	else {
		fprintf(stderr, "Malformed ISIS3 Cube");
	}

	return NULL;

}

// TODO move to the top
#define DEFAULT_TILE_SAMPLES 128
#define DEFAULT_TILE_LINES   128
#define KW_ISISCUBE "IsisCube"
#define KW_BANDS    "Bands"
#define KW_SAMPLES  "Samples"
#define KW_LINES    "Lines"
#define KW_TSAMPLES "TileSamples"
#define KW_TLINES   "TileLines"
#define KW_COREDATA "core"
#define KW_COREOBJNAME "Core"

const char *isis3KwToUpdate[] = {
	"Samples", "Lines", "Bands", "TileSamples", "TileLines",
	"StartByte", "Bytes", "Records"
};


static int
moveCoreDataToCube(Var *root){
	const char *coreObjType = "Core";
	char *coreObjName = NULL;
	Var *coreObj = NULL, *coreObjParent = NULL;
	Var *coreData = NULL;
	const char *coreDataObjName = "core";
	int rc = 0;

	if (find_struct(root, coreDataObjName, NULL) >= 0){
		coreData = remove_struct_by_key(root, strdup(coreDataObjName));
		if (coreData != NULL){
			mem_claim(coreData);

			if (findFirstIsis3ObjByType(root,coreObjType,&coreObj,&coreObjName,&coreObjParent)){
				add_struct(coreObj, strdup("data"), coreData);
				rc=1;
			}
			else {
				if (VERBOSE > 3)
					fprintf(stderr, "Unable to find \"%s\" obj\n", coreObjType);
			}
		}
		else {
			fprintf(stderr, "Unable to remove \"%s\" from top-level (%p)\n", coreDataObjName, root);
		}
	}
	else {
		if (VERBOSE > 3)
			fprintf(stderr, "Did not find \"%s\" at top level (%p)\n", coreDataObjName, root);
	}

	return rc;
}

static void
removeAndFreeVarsByKeys(Var *structObj, const char **keys, const int nKeys){
	int i;
	char *tmpName = NULL;
	Var *e = NULL;

	for(i=0; i<nKeys; i++){
		e = remove_struct_by_key(structObj, tmpName = strdup(keys[i]));
		if (e != NULL){
			mem_claim(e);
			fee_var(e);
		}
		else {
			if (VERBOSE > 3)
				fprintf(stderr, "Unable to find key \"%s\" in struct (%p).\n", keys[i], structObj);
			free(tmpName);
		}
	}
}

static int
updateDimsFromCoreData(Var *root){
	const char *coreObjType = "Core";
	char *coreObjName = NULL;
	Var *coreObj = NULL, *coreObjParent = NULL;
	const char *coreDataObjName = "data", *dimsObjName = "Dimensions";
	Var *coreDataObj = NULL;
	Var *dimsObj = NULL;
	const char *dimObjNames[] = { "Samples", "Lines", "Bands" };
	Var *fmtVar = NULL, *tSamplesVar = NULL, *tLinesVar = NULL;
	int samples=0, lines=0, bands=0, tSamples=0, tLines=0;

	if (findFirstIsis3ObjByType(root,coreObjType,&coreObj,&coreObjName,&coreObjParent)){
		if (find_struct(coreObj, coreDataObjName, &coreDataObj) < 0){
			fprintf(stderr, "Unable to find %s. Not updating %s.\n", coreDataObjName, dimsObjName);
			return 0;
		}
		if (find_struct(coreObj, dimsObjName, &dimsObj) < 0){
			add_struct(coreObj, strdup("Dimensions"), dimsObj = new_struct(0));
		}
		if (find_struct(coreObj, "Format", &fmtVar) < 0){
			add_struct(coreObj, strdup("Format"), fmtVar = newString("BandSequential"));
		}
		if (find_struct(coreObj, "TileSamples", &tSamplesVar) < 0){
		}
		if (find_struct(coreObj, "TileLines", &tLinesVar) < 0){
		}

		samples = GetX(coreDataObj);
		lines = GetY(coreDataObj);
		bands = GetZ(coreDataObj);

		// remove Samples, Lines and Bands
		//removeAndFreeVars(dimsObj, dimObjNames, sizeof(dimObjNames)/sizeof(char*));

		// add updated Samples, Lines and Bands
		add_struct(dimsObj, strdup("Samples"), newInt(samples));
		add_struct(dimsObj, strdup("Lines"), newInt(lines));
		add_struct(dimsObj, strdup("Bands"), newInt(bands));

		if (strcmp(V_STRING(fmtVar),"Tile") == 0){
			tSamples = (tSamplesVar == NULL)? 128: V_INT(tSamplesVar);
			tLines = (tLinesVar == NULL)? 128: V_INT(tLinesVar);
			
			tSamples = MIN(samples,tSamples);
			tLines = MIN(lines,tLines);

			add_struct(coreObj, strdup("TileSamples"), newInt(tSamples));
			add_struct(coreObj, strdup("TileLines"), newInt(tLines));
		}
	}
	else {
		if (VERBOSE > 3)
			fprintf(stderr, "Unable to find \"%s\" obj\n", coreObjType);
	}
	
	return 1;
}

static char *
varFmtToIsis3Type(Var *var){
	char *coreTypeStr = NULL;

	switch(V_TYPE(var)){
	case BYTE: coreTypeStr = "Byte"; break;
	case SHORT: coreTypeStr = "SignedWord"; break;
	case INT: coreTypeStr = "Integer"; break;
	case FLOAT:
	case DOUBLE: coreTypeStr = "Float"; break;
	}

	return coreTypeStr;
}

static int
updatePixelsFromCoreData(Var *root){
	const char *coreObjType = "Core";
	char *coreObjName = NULL;
	Var *coreObj = NULL, *coreObjParent = NULL;
	const char *coreDataObjName = "data", *pixelsObjName = "Pixels";
	Var *coreDataObj = NULL;
	Var *pixelsObj = NULL;

	if (findFirstIsis3ObjByType(root,coreObjType,&coreObj,&coreObjName,&coreObjParent)){
		if (find_struct(coreObj, coreDataObjName, &coreDataObj) < 0){
			fprintf(stderr, "Unable to find %s. Not updating %s.\n", coreDataObjName, pixelsObjName);
		}
		if (find_struct(coreObj, pixelsObjName, &pixelsObj) < 0){
			add_struct(coreObj, strdup(pixelsObjName), pixelsObj = new_struct(0));
			add_struct(pixelsObj, strdup("Type"), newString(strdup(varFmtToIsis3Type(coreObj))));
			add_struct(pixelsObj, strdup("ByteOrder"), newString("Lsb"));
			add_struct(pixelsObj, strdup("Base"), newFloat(0.0));
			add_struct(pixelsObj, strdup("Multiplier"), newFloat(1.0));
		}
	}

	return 1;
}

static int
moveHistoryFromCubeToTopLevel(Var *root){
	const char *isisCubeObjType = "IsisCube";
	char *isisCubeObjName = NULL;
	Var *isisCubeObj = NULL, *isisCubeObjParent = NULL;
	const char *histObjName = "History";
	Var *histObj = NULL;

	if (findFirstIsis3ObjByType(root,isisCubeObjType,&isisCubeObj,&isisCubeObjName,&isisCubeObjParent)){
		if (find_struct(isisCubeObj, histObjName, NULL) < 0){
			if (VERBOSE > 3)
				fprintf(stderr, "Did not find %s object in %s object (%p)\n", histObjName, isisCubeObjType, isisCubeObj);
		}
		else {
			histObj = remove_struct_by_key(isisCubeObj, histObjName);
			if (histObj == NULL){
				fprintf(stderr, "Unable to remove %s object from %s object (%p)\n", histObjName, isisCubeObjType, isisCubeObj);
			}
			else {
				mem_claim(histObj);
				add_struct(root, strdup(histObjName), histObj);
				return 1;
			}
		}
	}

	return 0;
}

static Var *
updateIsis3Struct(Var *root){
	const char *coreObjType = "Core";
	char *coreObjName = NULL;
	Var *coreObj = NULL, *coreObjParent = NULL;

	// TODO check to see if core is at the top-level
	// move core into IsisCube.Cube.data
	moveCoreDataToCube(root);

	// update dimensions and tile dimensions
	updateDimsFromCoreData(root);

	// update pixels group from core data
	updatePixelsFromCoreData(root);

	// reorg History by pushing history structs (either history or with >2 elements)  down into data sub-element
	undoReorgIsis3HistoryObj(root);

	// move IsisCube.Cube.History to top-level
	moveHistoryFromCubeToTopLevel(root);
	
	// TODO handle tables
}

static int
isReserved(const char *name){
	if (strcmp(name, ISIS3_OBJ_TYPE_KEY) == 0){
		return 1;
	}
	if (strcmp(name, ISIS3_STRUCT_TYPE_KEY) == 0){
		return 1;
	}
	return 0;
}

#define LVL_SPACES(level) (4*(level))

static int
writeIsis3LblArray(FILE *fp, const char *name, Var *e, Var *eUnit, int level){
	int nItems = 0, nLines = 0;
	int i;
	char **text = NULL;
	int rc = 0;
	char *units = NULL, *unitsTxt = NULL;

	if (eUnit == NULL){
		unitsTxt = "";
	}
	else {
		units = strdupa(V_STRING(eUnit));
		trim(units,NULL);
		unitsTxt = (char *)alloca(strlen(units)+5);
		sprintf(unitsTxt, " <%s>", units);
	}

	switch(V_TYPE(e)){
	case ID_VAL:
		switch(V_FORMAT(e)){
		case BYTE:
		case SHORT:
		case INT:
			nItems = V_DSIZE(e);
			fprintf(fp, "%*s%s = (", LVL_SPACES(level), "", name);
			for(i=0; i<nItems; i++){
				if (i>0)
					fprintf(fp, ", ");

				fprintf(fp, "\"%d\"", extract_int(e, i));
			}
			fprintf(fp, ")%s\n", unitsTxt);
			break;

		case FLOAT:
		case DOUBLE:
			nItems = V_DSIZE(e);
			fprintf(fp, "%*s%s = (", LVL_SPACES(level), "", name);
			for(i=0; i<nItems; i++){
				if (i>0)
					fprintf(fp, ", ");

				fprintf(fp, "\"%.1g\"", extract_double(e, i));
			}
			fprintf(fp, ")%s\n", unitsTxt);
			break;
		}
		break;

	case ID_TEXT:
		nLines = V_TEXT(e).Row;
		text = V_TEXT(e).text;

		fprintf(fp, "%*s%s = (", LVL_SPACES(level), "", name);
		for(i=0; i<nLines; i++){
			if (i>0)
				fprintf(fp, ", ");

			fprintf(fp, "\"%s\"", text[i]);
		}
		fprintf(fp, ")\n");
		break;
	}

	return 1;
}

static int
strHasSpaces(const char *str){
	int i, n = strlen(str);

	for(i=0; i<n; i++){
		if (isspace(str[i])){
			return 1;
		}
	}

	return 0;
}

static int
writeIsis3LblVal(FILE *fp, const char *name, Var *e, Var *eUnit, int level){
	int nItems = 0, nLines = 0;
	int i;
	char **text = NULL;
	int rc = 0;
	char *units = NULL, *unitsTxt = NULL;
	int hasSpaces = 1;

	if (eUnit == NULL){
		unitsTxt = "";
	}
	else {
		units = strdupa(V_STRING(eUnit));
		trim(units,NULL);
		unitsTxt = (char *)alloca(strlen(units)+5);
		sprintf(unitsTxt, " <%s>", units);
	}

	switch(V_TYPE(e)){
	case ID_VAL:
		switch(V_FORMAT(e)){
		case BYTE:
		case SHORT:
		case INT:
			fprintf(fp, "%*s%s = %d%s\n", LVL_SPACES(level), "", name, extract_int(e,0), unitsTxt);
			break;
		case FLOAT:
		case DOUBLE:
			fprintf(fp, "%*s%s = %g%s\n", LVL_SPACES(level), "", name, extract_double(e,0), unitsTxt);
			break;
		}
		break;
	// TODO only enclose in double quotes if the word has spaces in it
	case ID_STRING:
		hasSpaces = strHasSpaces(V_STRING(e));;
		fprintf(fp, "%*s%s = %s%s%s\n", LVL_SPACES(level), "", name,
			(hasSpaces?"\"":""), V_STRING(e), (hasSpaces?"\"":""));
		break;
	}

	return 1;
}

#define SFX_UNITS "_units"
#define PFX_PTR   "ptr_to_"

static char *
buildUnitKey(const char *name){
	static char unitKey[1024];

	sprintf(unitKey,"%s%s", name, SFX_UNITS);

	return unitKey;
}

static int
structIsForObject(Var *s){
	Var *objTypeVar = NULL;
	int i, n = sizeof(ISIS3_KNOWN_OBJECTS)/sizeof(char *);

	if (V_TYPE(s) == ID_STRUCT){
		find_struct(s, ISIS3_OBJ_TYPE_KEY, &objTypeVar);

		if (objTypeVar != NULL){
			for(i=0; i<n; i++){
				if (strcmp(ISIS3_KNOWN_OBJECTS[i], V_STRING(objTypeVar)) == 0){
					return 1;
				}
			}
		}
		else if (find_struct(s, "data", NULL) >= 0){
			return 1;
		}
	}

	return 0;
}

static int
writeIsis3Lbl0(Var *root, const char *rootName, FILE *fp, int level){
	int i=0, j=0, n=0;
	int nLines=0;
	char **text = NULL;
	char *name = NULL;
	Var *e = NULL, *eUnit = NULL;
	char *structType = NULL;

	if (V_TYPE(root) != ID_STRUCT){
		return 0;
	}

	n = get_struct_count(root);
	for(i=0; i<n; i++){

		get_struct_element(root, i, &name, &e);
		if (V_TYPE(e) == ID_STRUCT){
			if (level > 0 || (level == 0 && i>0)){
				fprintf(fp, "%*s\n", LVL_SPACES(level), "");
			}
			structType = (structIsForObject(e))? "Object": "Group";
			fprintf(fp, "%*s%s = %s\n", LVL_SPACES(level), "", structType, name);
			writeIsis3Lbl0(e, name, fp, level+1);
			fprintf(fp, "%*sEnd_%s\n", LVL_SPACES(level), "", structType);
		}
		else {
			if (isReserved(name)){
				continue;
			}
			// (strcmp(rootName,"Core") == 0 && strcmp(name,"data") == 0)
			if (strcmp(name,"data") == 0){
				continue;
			}
			if (strstr(name,SFX_UNITS) != NULL && 
				strstr(name,SFX_UNITS) == (name+strlen(name)-strlen(SFX_UNITS))){
				continue;
			}
			if (strncmp(name,PFX_PTR,strlen(PFX_PTR)) == 0){
				continue;
			}

			// find units
			find_struct(root, buildUnitKey(name), &eUnit);

			switch(V_TYPE(e)){
			case ID_VAL:
				if (V_DSIZE(e) > 1){
					writeIsis3LblArray(fp, name, e, eUnit, level);
				}
				else {
					writeIsis3LblVal(fp, name, e, eUnit, level);
				}
				break;

			case ID_STRING:
				writeIsis3LblVal(fp, name, e, eUnit, level);
				break;

			case ID_TEXT:
				writeIsis3LblArray(fp, name, e, eUnit, level);
				break;
			}

			// TODO keep track of StartByte and ByteSize
		}
	}

	if (level == 0){
		fprintf(fp, "%*sEnd\n", LVL_SPACES(level), "");
	}

	return 1;
}

static int
writeIsis3Lbl(Var *root, FILE *fp){
	return writeIsis3Lbl0(root, "root", fp, 0);
}

static void
swapBytes(char *bytes, int n){
	int i;
	char tmp;

	for(i=0; i<n/2; i++){
		tmp = bytes[i];
		bytes[i] = bytes[n-1-i];
		bytes[n-1-i] = tmp;
	}
}

static char *
convertDoubleToExtFmt(double v, iom_edf edf){
	static char out[8];

	switch(edf){
	case iom_LSB_INT_1:
	case iom_MSB_INT_1: *((unsigned char *)out) = (unsigned char)v; break;

	case iom_LSB_INT_2:
	case iom_MSB_INT_2: *((short *)out) = (short)v; break;

	case iom_LSB_INT_4:
	case iom_MSB_INT_4: *((int *)out) = (int)v; break;

	case iom_LSB_IEEE_REAL_4:
	case iom_MSB_IEEE_REAL_4: *((float *)out) = (float)v; break;

	case iom_LSB_IEEE_REAL_8:
	case iom_MSB_IEEE_REAL_8: *((double *)out) = v; break;
	}

	switch(edf){
	#if WORDS_BIGENDIAN
	case iom_LSB_INT_2:
	case iom_LSB_IEEE_REAL_4:
	case iom_LSB_IEEE_REAL_8:
		swapBytes(out,iom_NBYTES(edf));
		break;
	#else
	case iom_MSB_INT_2:
	case iom_MSB_INT_4:
	case iom_MSB_IEEE_REAL_4:
	case iom_MSB_IEEE_REAL_8:
		swapBytes(out,iom_NBYTES(edf));
		break;
	#endif
	}

	return out;
}

static char *
convertDataToExtFmt(Var *dataObj, double base, double multiplier, iom_edf edf){
	long dataSize = V_DSIZE(dataObj);
	char *obuff = NULL;
	double d;
	int itemBytes = iom_NBYTES(edf);
	const int  *dims = V_SIZE(dataObj);
	int  org = V_ORG(dataObj);
	int x, y, z;
	size_t idx;
	int  oOrg = BSQ;
	int  oDims[3] = { GetX(dataObj), GetY(dataObj), GetX(dataObj) };
	int i;

	obuff = (char *)calloc(dataSize, itemBytes);

	if (obuff != NULL){
		for(i=0; i<dataSize; i++){
			d = extract_double(dataObj, i);
			d = (d - base)/multiplier; // reverse of d = dn * multiplier + base

			// save unscaled value in the output buffer in BSQ org
			iom_Xpos(i, org, dims, &x, &y, &z);
			idx = iom_Cpos(x, y, z, oOrg, oDims);
			memcpy(obuff + idx*itemBytes, convertDoubleToExtFmt(d,edf), itemBytes);
		}
	}

	return obuff;
}

// assumes data is in BSQ org
static int
writeTiledData(FILE *fp, int bytes_per_sample, int samples, int lines, int bands, int tile_width, int tile_height, const char *data){
	int x = samples, y = lines, z = bands;
	int x_tiles, y_tiles;
	size_t buffer_size = (size_t) tile_width * (size_t) tile_height;
	size_t data_size = (size_t) x * (size_t) y * (size_t) z;
	char *buffer = NULL;
	int tile_x, tile_y, tile_z, row_stride, tile_row_bytes, x_tile_idx, y_tile_idx, i;
	size_t src_offset, dest_offset;
	int actual_tile_width, actual_tile_height;
	int write_successful;
	int rc = 1;

    x_tiles = (int) ceil(x / (double) tile_width); // number of tiles in x-direction
    y_tiles = (int) ceil(y / (double) tile_height); // number of tiles in y-direction

    row_stride = x * bytes_per_sample; // Assume BSQ: each band will be read separately

	tile_row_bytes = tile_width * bytes_per_sample;

    buffer = (unsigned char *) malloc(buffer_size * (size_t)bytes_per_sample);

    if (buffer == NULL) {
		fprintf(stderr, "Unable to allocate %ld bytes.\n", (buffer_size)* (size_t)bytes_per_sample);
		if (buffer) free(buffer);
		return 0;
    }

	write_successful = 1;

	for (tile_z = 0; write_successful && tile_z < z; tile_z++) {

		for (tile_y = 0; write_successful && tile_y < y; tile_y += tile_height) {
			y_tile_idx = tile_y / tile_height;
			actual_tile_height = MIN(y, tile_y + tile_height) - tile_y;

			for (tile_x = 0; write_successful && tile_x < x; tile_x += tile_width) {
				x_tile_idx = tile_x / tile_width;
				actual_tile_width = MIN(x, tile_x + tile_width) - tile_x;

				for (i = 0; i < actual_tile_height; i++) {
					dest_offset = i * tile_row_bytes;
					src_offset = (tile_z * y * row_stride) // (a) point to start of band
						+ (tile_y * row_stride) // (b) point to the start of the rows covering tile_y within (a)
						+ (x_tile_idx * tile_row_bytes)  // (c) point to the start of columns covering tile_x within (b)
						+ (i * row_stride);  // (d) point to the start of row within tile_x, tile_y

					memcpy(buffer + dest_offset, data + src_offset, actual_tile_width * bytes_per_sample);
				}
				write_successful = (fwrite(buffer, bytes_per_sample, buffer_size, fp) == buffer_size);
			}
		}
	}

	if (!write_successful){
		rc = -1;
	}

	free(buffer);
	return rc;
}

static int
writeIsis3CoreData(Var *root, FILE *fp, const char *fileName){
	const char *coreObjType = "Core";
	char *coreObjName = NULL;
	Var *coreObj = NULL, *coreObjParent = NULL;
	const char *coreDataObjName = "data", *dimsObjName = "Dimensions", *pixelsObjName = "Pixels";
	Var *coreDataObj = NULL, *pixelsObj = NULL, *typeVar = NULL, *byteOrderVar = NULL;
	Var *dimsObj = NULL;
	const char *dimObjNames[] = { "Samples", "Lines", "Bands" };
	Var *fmtVar = NULL, *tSamplesVar = NULL, *tLinesVar = NULL;
	Var *multiplierVar = NULL, *baseVar = NULL;
	int samples=0, lines=0, bands=0, tSamples=0, tLines=0;
	double base = 0.0, multiplier = 1.0;
	char *oData = NULL;
	int oItemBytes = 0;
	ssize_t nItems = 0, nWritten = 0;

	if (findFirstIsis3ObjByType(root,coreObjType,&coreObj,&coreObjName,&coreObjParent)){
		if (find_struct(coreObj, coreDataObjName, &coreDataObj) < 0){
			fprintf(stderr, "ERROR! Unable to find %s in %s.\n", coreDataObjName, coreObjType);
			return 0;
		}

		find_struct(coreObj, pixelsObjName, &pixelsObj);
		find_struct(pixelsObj, "Type", &typeVar);
		find_struct(pixelsObj, "ByteOrder", &byteOrderVar);
		find_struct(pixelsObj, "Base", &baseVar);
		find_struct(pixelsObj, "Multiplier", &multiplierVar);

		find_struct(coreObj, dimsObjName, &dimsObj);
		find_struct(coreObj, "Format", &fmtVar);
		find_struct(coreObj, "TileSamples", &tSamplesVar);
		find_struct(coreObj, "TileLines", &tLinesVar);

		samples = GetX(coreDataObj);
		lines = GetY(coreDataObj);
		bands = GetZ(coreDataObj);
		nItems = (ssize_t)samples * (ssize_t)lines * (ssize_t)bands;

		if (strcmp(V_STRING(fmtVar), "Tile") == 0){
			tSamples = extract_int(tSamplesVar,0);
			tLines = extract_int(tLinesVar,0);
		}

		// reverse the application of scale and offset
		// convert to external format in BSQ org
		iom_edf eFmt = iomConvertIsis3Type(V_STRING(typeVar), V_STRING(byteOrderVar));
		oItemBytes = iom_NBYTES(eFmt);

		base = extract_double(baseVar, 0);
		multiplier = extract_double(multiplierVar, 0);

		oData = convertDataToExtFmt(coreDataObj, base, multiplier, eFmt);
		if (oData != NULL){
			if (strcmp(V_STRING(fmtVar), "Tile") == 0){
				writeTiledData(fp, oItemBytes, samples, lines, bands, tSamples, tLines, oData);
			}
			else {
				if ((nWritten = fwrite(oData, oItemBytes, nItems, fp)) != nItems){
					fprintf(stderr, "writeIsis3CoreData(): Failed to write %ld items, actual written %ld\n",
						nItems, nWritten);
					perror(fileName);
				}
			}
			
			free(oData);
		}
	}

	return 1;
}

static int
updateKwValInObj(Var *root, const char *objType, const char *kwName, Var *newKwVal)
{
	char *objName = NULL;
	Var *obj = NULL, *objParent = NULL;
	Var *kwVal = NULL;

	if (findFirstIsis3ObjByType(root,objType,&obj,&objName,&objParent)){
		if (find_struct(obj, kwName, &kwVal) < 0){
			fprintf(stderr, "ERROR! Unable to find %s in %s object.\n", kwName, objType);
			return 0;
		}
		add_struct(obj, strdup(kwName), newKwVal);
	}
	return 1;
}

static int
updateKwIntValInObj(Var *root, const char *objType, const char *kwName, const int newKwVal)
{
	int rc = 0;
	Var *newKwValVar = NULL;

	rc = updateKwValInObj(root, objType, kwName, newKwValVar = newInt(newKwVal));
	if (!rc){
		mem_claim(newKwValVar);
		free_var(newKwValVar);
	}

	return rc;
}

static int
updateKwDblValInObj(Var *root, const char *objType, const char *kwName, const double newKwVal)
{
	int rc = 0;
	Var *newKwValVar = NULL;

	rc = updateKwValInObj(root, objType, kwName, newKwValVar = newDouble(newKwVal));
	if (!rc){
		mem_claim(newKwValVar);
		free_var(newKwValVar);
	}

	return rc;
}


static int
updateLabelSize(Var *root, ssize_t labelSize){
	return updateKwIntValInObj(root, "Label", "Bytes", labelSize);
}

static int
updateIsis3CoreStartAndSize(Var *root, ssize_t coreStart, ssize_t coreSize){
	return updateKwIntValInObj(root, "Core", "StartByte", coreStart);
}

// TODO START
static Var * 
do_writeISIS3(Var *obj, char *ISIS3_filename, char *bsqTile, int valTs, int valTl)
{

	FILE *fp = NULL;
	Var *objCopy = NULL;
	size_t labelSize = 0;
	size_t objStart = 0, objSize = 0;

	if ((fp = fopen(ISIS3_filename, "wb+")) == NULL) {
		fprintf(stderr, "Unable to open file: %s\n", ISIS3_filename);
		return NULL;
	}

	objCopy = V_DUP(obj);
	updateIsis3Struct(objCopy);
	writeIsis3Lbl(objCopy, fp);

	// get the file size, pad by some amount to get label size
	labelSize = ftell(fp);
	labelSize = ((int)(labelSize / 1024.0 + 1.5))*1024;
	if (fseek(fp, labelSize, SEEK_SET) < 0){ // position ot the end of label
		fprintf(stderr, "Unable to seek to offset %ld in file %s\n", labelSize, ISIS3_filename);
		perror(ISIS3_filename);
	}
	if (VERBOSE > 3)
		fprintf(stderr, "Updating Label.Bytes to %d\n", labelSize);
	if (!updateLabelSize(objCopy, labelSize)){
		fprintf(stderr, "Failed updating Label.Bytes to %d\n", labelSize);
	}

	// TODO write data for all objects retaining offsets and sizes
	
	// write core and update its start and size in the label
	objStart = ftell(fp);
	writeIsis3CoreData(objCopy, fp, ISIS3_filename);
	objSize = ftell(fp) - objStart;
	if (VERBOSE > 3)
		fprintf(stderr, "Updating Core.StartByte to %d\n", objStart+1);
	if (!updateIsis3CoreStartAndSize(objCopy, objStart+1, objSize)){
		fprintf(stderr, "Failed updating Core.StartByte to %d\n", objStart+1);
	}

	//writeIsis3Table(root, fp, ISIS3_filename);
	//writeIsis3OriginalLbl(root, fp, ISIS3_filename);

	// rewind file
	rewind(fp);

	// rewrite label with upated start and size values
	writeIsis3Lbl(objCopy, fp);

	fclose(fp);

	// release space allocated for dupliate struct
	mem_claim(objCopy);
	free_var(objCopy);

	return NULL;
}

Var *
ReadISIS3(vfuncptr func, Var * arg)
{
	Var *fn = NULL;
	char *filename = NULL;
	int data = 1;  // parse the cube
	int use_names = 0; // reverse name and info if 1
	int use_units = 0; // use the units field if 1
	int include_tables = 0;
	int include_original_label = 0;
	int mimic_io_module = 0;
	int i;

	/*
	 * If the user inputs load_isis3() or load_ISIS3()
	 * with empty paren's, bail out
	 */

	if (arg == NULL) {
		parse_error(
				"No parameter list supplied--must at least supply an input file name.\n");
		return (NULL);
	}

	Alist alist[8];
	alist[0] = make_alist("filename", ID_UNK, NULL, &fn);
	alist[1] = make_alist("data", INT, NULL, &data);
	alist[2] = make_alist("use_names", INT, NULL, &use_names);
	alist[3] = make_alist("use_units", INT, NULL, &use_units);
	alist[4] = make_alist("incl_tables", INT, NULL, &include_tables);
	alist[5] = make_alist("incl_orglbl", INT, NULL, &include_original_label);
	alist[6] = make_alist("mimic_io_module", INT, NULL, &mimic_io_module);
	alist[7].name = NULL;

	if (parse_args(func, arg, alist) == 0) {
		return (NULL);
	}

	/* Handle loading many filenames */
	if (V_TYPE(fn) == ID_TEXT) {
		Var *s = new_struct(V_TEXT(fn).Row);
		for (i = 0; i < V_TEXT(fn).Row; i++) {
			filename = strdup(V_TEXT(fn).text[i]);
			Var *t = do_loadISIS3(func, filename, data, use_names, use_units, include_tables, include_original_label, mimic_io_module);
			if (t) {
				(s, filename, t);
			}
		}
		if (get_struct_count(s)) {
			return (s);
		} else {
			free_struct(s);
			return (NULL);
		}
	} else if (V_TYPE(fn) == ID_STRING) {
		filename = V_STRING(fn);
		return (do_loadISIS3(func, filename, data, use_names, use_units, include_tables, include_original_label, mimic_io_module));
	} else {
		parse_error("Illegal argument to function %s(%s), expected STRING",
				func->name, "filename");
		return (NULL);
	}
}



// TODO handle array followed by units
/* Read a parameter = value label line. The line can span multiple text lines, e.g.
 * for arrays and such.
 */
static int
read_pvl_line(FILE *fp, char *line, long file_limit){
	int c, cc;
	int i = 0;
	int inquotes = 0, paren_count = 0;
	int inescape = 0, continued = 0;

	if (feof(fp) || (file_limit >= 0 && ftell(fp) >= file_limit)){
		return 0;
	}

	while((file_limit < 0 || (file_limit >= 0 && ftell(fp) < file_limit)) && (c = fgetc(fp))){
		if (isprint(c)){
			if (continued && isspace(c)){
				// skip spaces at the start of continued lines
			}
			else {
				line[i++] = c;
				continued = 0;
			}

			switch(c){
			case '"': inquotes = (!inescape)? !inquotes: inquotes; break; // flip whether we are in quotes
			case '(': paren_count += (!inquotes)? 1: 0; break;
			case ')': paren_count -= (!inquotes)? 1: 0; break;
			default:  break;
			}

			inescape = (!inescape && c == '\\')? 1: 0; // used for next char
		}
		else if (c == '\n' || c == '\r'){
			if (!(inquotes || paren_count > 0)){
				line[i++] = c;
			}
			else {
				int j=i;
				while(j>=0 && isspace(line[j])){
					j--;
				}
				if (j<0 || line[j] != '-'){
					line[i++] = ' ';
				}
			}

			cc = fgetc(fp);
			if ((c == '\n' && cc == '\r') || (c == '\r' && cc == '\n')){
				if (!(inquotes || paren_count > 0)){
					line[i++] = cc;
				}
			}
			else {
				ungetc(cc, fp);
			}

			if (!(inquotes || paren_count > 0)){
				continued = 0;
				break; // newline outside of string or parenthesized expression terminates the current param = value line
			}
			else {
				continued = 1;
			}
		}
		else {
			ungetc(c, fp);
			break;
		}
	}

	line[i] = '\0';

	return 1;
}

static int
split_str(char *str, const char *delim, int *count, char ***pcs){
	int n = 0;
	char *tok = NULL;

	*count = 0;
	*pcs = NULL;
	while(tok = strtok(str, delim)){
		str = NULL;
		*pcs = (char **)realloc(*pcs, (*count + 1)*sizeof(char **));
		if (*pcs == NULL){
			fprintf(stderr,"split_str(): ERROR! Unable to realloc %ld bytes. Stopping early.\n", (*count + 1)*sizeof(char **));
			break;
		}
		(*pcs)[(*count) ++] = tok;
	}

	return *count;
}

static char *
buildName(Var *s, const char *str){
	char *name;
	char *fixedName;
	
	name = (char *)alloca(strlen(str)+1);
	strcpy(name, str);
	trim(name, "\"");
	name = gen_next_unused_name_instance(name, s, 1);
	fixedName = fix_name(name,0);
	free(name);

	return fixedName;
}

static int
atomicValType(const char *val, int *i, double *d, const char **str){
	int n = strlen(val);
	int val_type = 0;
	char *local_val;
	char *end;
	
	strcpy(local_val = (char *)alloca(strlen(val)+1), val);
	trim(local_val, NULL);

	*i = strtol(local_val, &end, 10);
	if (val_type == 0 && (local_val+n) == end){
		val_type = 1;
	}

	*d = strtod(local_val, &end);
	if (val_type == 0 && (local_val+n) == end){
		val_type = 2;
	}

	*str = val;
	if (val_type == 0){
		val_type = 3;
	}

	return val_type;
}

static Var *
parseAtomicVal(const char *val){
	double d = 0;
	int i = 0;
	const char *str = NULL;
	Var *v = NULL;
	
	switch(atomicValType(val, &i, &d, &str)){
	case 1: v = newInt(i); break;
	case 2: v = newDouble(d); break;
	case 3: v = newString(strdup(str)); break;
	}

	return v;
}

// TODO handle units after array
static Var *
parse1dArrayVal(const char *val_str){
	char *str;
	int npcs = 0;
	char **pcs = NULL;
	int max_type = 1, val_type;
	int i;
	int *iarray;
	double *darray;
	char **sarray;
	Var *v = NULL;

	// TODO extract the units first then process the rest as an array

	strcpy(str = (char *)alloca(strlen(val_str)+1), val_str);
	split_str(str, "(),", &npcs, &pcs);

	iarray = (int *)calloc(npcs, sizeof(int *));
	darray = (double *)calloc(npcs, sizeof(double *));
	sarray = (char **)calloc(npcs, sizeof(char *));

	for(i=0; i<npcs; i++){
		trim(pcs[i], NULL);
		val_type = atomicValType(pcs[i], &iarray[i], &darray[i], &sarray[i]);
		max_type = (val_type > max_type)? val_type: max_type;
	}

	switch(max_type){
	case 1:
		free(darray);
		free(sarray);
		v = newVal(BSQ, npcs, 1, 1, INT, iarray);
		break;
	case 2:
		free(iarray);
		free(sarray);
		v = newVal(BSQ, npcs, 1, 1, DOUBLE, darray);
		break;
	case 3:
		free(iarray);
		free(darray);
		for(i=0; i<npcs; i++){
			sarray[i] = strdup(sarray[i]);
		}
		v = newText(npcs, sarray);
		break;
	}

	return v;
}

/**
 * Remove unit part from the input str by putting a '\0' at the
 * unit '<'. The unit part is trimmed of '<>' and spaces and returned.
 * If no units, NULL is returned.
 */
static char *
removeUnits(char *str){
	char *right = strrchr(str, '>');
	char *left = strrchr(str, '<');

	if (left != NULL && right != NULL && left < right){
		/* we have: value <unit> */
		*left = '\0';
		left++;

		trim(left, "<> ");

		return left;
	}

	return NULL;
}

static Var *
parseAndAddKeyVal(Var *root, const char *key_str, const char *val_str, int add_units){
	Var *v = NULL;
	char *str;
	int npcs = 0, i;
	char **pcs = NULL;
	char *key_units = NULL;
	char *key = NULL;
	char *units = NULL;
	
	strcpy(key = (char *)alloca(strlen(key_str)+10), key_str);
	if (key_str[0] == '^'){
		sprintf(key, "%s%s", PFX_PTR, &key_str[1]);
	}

	strcpy(str = (char *)alloca(strlen(val_str)+1), val_str);
	trim(str, NULL);

	if (str[0] == '"'){
		/* string value, remove double quotes and add */
		trim(str, "\"");
		add_struct(root,strdup(key),v=newString(strdup(str)));
	}
	else if (str[0] == '('){
		/* array of values optionally followed by <unit> */
		units = removeUnits(str);
		add_struct(root,strdup(key),v=parse1dArrayVal(trim(str,NULL)));

		if (units != NULL && add_units){
			/* we have: (array) <unit> */
			key_units = strdup(buildUnitKey(key));
			add_struct(root,key_units,newString(strdup(trim(units,NULL))));
		}
	}
	else {
		/* value optionally follwed by <unit> */
		units = removeUnits(str);
		add_struct(root,strdup(key),v=parseAtomicVal(trim(str,NULL)));

		if (units != NULL && add_units){
			/* we have: value <unit> */
			key_units = strdup(buildUnitKey(key));
			add_struct(root,key_units,newString(strdup(trim(units,NULL))));
		}
	}
	
	return v;
}

static const char *
getStrKeyValFromStruct(Var *s, const char *key, const char *notFoundVal){
	Var *e = NULL;
	find_struct(s,key,&e);
	return e != NULL? V_STRING(e): notFoundVal;
}

static int
getIntKeyValFromStruct(Var *s, const char *key, const int notFoundVal){
	Var *e = NULL;
	find_struct(s,key,&e);
	return e != NULL? V_INT(e): notFoundVal;
}

static double
getDblKeyValFromStruct(Var *s, const char *key, const double notFoundVal){
	Var *e = NULL;
	find_struct(s,key,&e);
	return e != NULL? V_DOUBLE(e): notFoundVal;
}

iom_edf
iomConvertIsis3Type(const char *type, const char *byteOrder)
{
    int format = iom_EDF_INVALID; /* Assume invalid format to start with */
    char *q;
    
	if (strcmp(type,"UnsignedByte") == 0){
		format = strcmp(byteOrder,"Msb") == 0? iom_MSB_INT_1: iom_LSB_INT_1;
	}
	else if (strcmp(type,"SignedWord") == 0){
		format = strcmp(byteOrder,"Msb") == 0? iom_MSB_INT_2: iom_LSB_INT_2;
	}
	else if (strcmp(type,"Integer") == 0){
		format = strcmp(byteOrder,"Msb") == 0? iom_MSB_INT_4: iom_LSB_INT_4;
	}
	else if (strcmp(type,"Real") == 0){
		format = strcmp(byteOrder,"Msb") == 0? iom_MSB_IEEE_REAL_4: iom_LSB_IEEE_REAL_4;
	}
	else {
		format = iom_LSB_INT_1;
	}
    return(format);
}

static int
readTiledData(FILE *fp, int bytes_per_sample, int samples, int lines, int bands, int tile_width, int tile_height, char **output){
	int x = samples, y = lines, z = bands;
	int x_tiles, y_tiles;
	size_t buffer_size = (size_t) tile_width * (size_t) tile_height;
	size_t data_size = (size_t) x * (size_t) y * (size_t) z;
	char *buffer = NULL, *data = NULL;
	int tile_x, tile_y, tile_z, row_stride, tile_row_bytes, x_tile_idx, y_tile_idx, i;
	size_t src_offset, dest_offset;
	int actual_tile_width, actual_tile_height;
	int read_successful;
	int rc = 1;

    x_tiles = (int) ceil(x / (double) tile_width); // number of tiles in x-direction
    y_tiles = (int) ceil(y / (double) tile_height); // number of tiles in y-direction

    row_stride = x * bytes_per_sample; // Assume BSQ: each band will be read separately

	tile_row_bytes = tile_width * bytes_per_sample;

    buffer = (unsigned char *) malloc(buffer_size * (size_t)bytes_per_sample);
    data = (unsigned char *) malloc(data_size * (size_t)bytes_per_sample);

    if (data == NULL || buffer == NULL) {
		fprintf(stderr, "Unable to allocate %ld bytes.\n", (buffer_size + data_size)* (size_t)bytes_per_sample);
		if (buffer) free(buffer);
		if (data) free(data);
		return 0;
    }

	read_successful = 1;

	for (tile_z = 0; read_successful && tile_z < z; tile_z++) {

		for (tile_y = 0; read_successful && tile_y < y; tile_y += tile_height) {
			y_tile_idx = tile_y / tile_height;
			actual_tile_height = MIN(y, tile_y + tile_height) - tile_y;

			for (tile_x = 0; read_successful && tile_x < x; tile_x += tile_width) {
				x_tile_idx = tile_x / tile_width;
				actual_tile_width = MIN(x, tile_x + tile_width) - tile_x;

				read_successful = (fread(buffer, bytes_per_sample, buffer_size, fp) == buffer_size);
				if (read_successful){
					for (i = 0; i < actual_tile_height; i++) {
						src_offset = i * tile_row_bytes;
						dest_offset = (tile_z * y * row_stride) // (a) point to start of band
							+ (tile_y * row_stride) // (b) point to the start of the rows covering tile_y within (a)
							+ (x_tile_idx * tile_row_bytes)  // (c) point to the start of columns covering tile_x within (b)
							+ (i * row_stride);  // (d) point to the start of row within tile_x, tile_y

						memcpy(data + dest_offset, buffer + src_offset, actual_tile_width * bytes_per_sample);
					}
				}
			}
		}
	}

	if (!read_successful){
		rc = -1;
	}

	free(buffer);
	*output = data;

	return rc;
}

static double
getDnAsDouble(iom_idf iFmt, const char *data){
	double dn;

	switch(iFmt){
	case iom_BYTE:  dn = (double)*(const unsigned char *)(data); break;
	case iom_SHORT: dn = (double)*(const short *)(data); break;
	case iom_FLOAT: dn = (double)*(const float *)(data); break;
	default:        dn = 0; break;
	}

	return dn;
}

static double
getDnAsDoubleAlt(iom_idf iFmt, const char *data){
	double dn;
	unsigned char uc;
	short s;
	float f;

	switch(iFmt){
	case iom_BYTE:  memcpy(&uc, data, sizeof(uc)); dn = (double)uc; break;
	case iom_SHORT: memcpy(&s,  data, sizeof(s));  dn = (double)s; break;
	case iom_FLOAT: memcpy(&f,  data, sizeof(f));  dn = (double)f; break;
	default:        dn = 0; break;
	}

	return dn;
}

static char *
buildDataFileName(Var *coreObj, const char *objType, const char *lblFileName){
	char ptrKey[1024];
	char *tmpStr = NULL, *dataFileName = NULL, *detachedDataFileName = NULL;

	sprintf(ptrKey, "%s%s", PFX_PTR, objType);
	detachedDataFileName = getStrKeyValFromStruct(coreObj, ptrKey, NULL);

	tmpStr = alloca(strlen(lblFileName)+1);
	strcpy(tmpStr, lblFileName);
	if (detachedDataFileName == NULL){
		dataFileName = tmpStr;
	}
	else{
		dataFileName = (char *)alloca(strlen(lblFileName)+strlen(detachedDataFileName)+10);
		sprintf(dataFileName, "%s/%s", dirname(tmpStr), detachedDataFileName);
	}

	return strdup(dataFileName);
}

// TODO check existance of needed keywords before jumping into using them

static Var *
readIsis3Core(Var *coreObj, const char *lblFileName){
	int samples = 0, lines = 0, bands = 0;
	int isTiled = 0, tLines = 0, tSamples = 0;
	double base = 0, multiplier = 1.0;
	Var *eDims = NULL, *ePixels = NULL, *e = NULL;
	const char *orgStr = NULL, *fmtStr = NULL, *typeStr = NULL, *byteOrderStr = NULL;
	//const char *detachedDataFileName = NULL;
	int org, startByte = 0;
	iom_edf eFmt;
	iom_idf iFmt, oiFmt;
	fpos_t savedPos;
	FILE *dfp;
	char *dataFileName = NULL; 
	int rc;
	char *data = NULL;
	Var *result = NULL;
	size_t dataSize;
	ssize_t ii;
	//char *tmpStr; 


	//detachedDataFileName = getStrKeyValFromStruct(coreObj, "ptr_to_Core", NULL);
	startByte = getIntKeyValFromStruct(coreObj, "StartByte", 0);
	fmtStr = getStrKeyValFromStruct(coreObj, "Format", NULL);
	tSamples = getIntKeyValFromStruct(coreObj, "TileSamples", 0);
	tLines = getIntKeyValFromStruct(coreObj, "TileLines", 0);
	if (fmtStr == NULL){
		fmtStr = (tSamples > 0 && tLines > 0)? "Tile": "BandSequential";
	}
	org = BSQ;

	find_struct(coreObj,"Dimensions",&eDims);
	if (eDims == NULL){
		fprintf(stderr, "readIsis3Core(): Cannot find \"Dimensions\" group in \"Core\"\n");
		return 0;
	}
	samples = getIntKeyValFromStruct(eDims,"Samples",0);
	lines = getIntKeyValFromStruct(eDims,"Lines",0);
	bands = getIntKeyValFromStruct(eDims,"Bands",0);
	dataSize = (size_t)samples*(size_t)lines*(size_t)bands;

	find_struct(coreObj,"Pixels",&ePixels);
	if (ePixels == NULL){
		fprintf(stderr, "Cannot find \"Pixels\" group in \"Core\"\n");
		return 0;
	}

	typeStr = getStrKeyValFromStruct(ePixels, "Type", NULL);
	byteOrderStr = getStrKeyValFromStruct(ePixels, "ByteOrder", "Lsb");
	base = getDblKeyValFromStruct(ePixels,"Base",0.0);
	multiplier = getDblKeyValFromStruct(ePixels,"Multiplier",1.0);

	eFmt = iomConvertIsis3Type(typeStr, byteOrderStr);
	//iFmt = iom_Eformat2Iformat(eFmt);

	/* data file could be detached - determine the file we need to read the data */
	dataFileName = buildDataFileName(coreObj, "Core", lblFileName);

	if (VERBOSE > 2)
		fprintf(stderr, "Reading Core from \"%s\" at start byte %d\n", dataFileName, startByte);
	if ((dfp = fopen(dataFileName,"rb")) == NULL){
		perror(dataFileName);
	}
	else {
		if (fseek(dfp, startByte-1, SEEK_SET) != 0){
			perror(dataFileName);
		}
		else {
			if (strcmp(fmtStr,"Tile") == 0){
				rc = readTiledData(dfp, iom_NBYTES(eFmt), samples, lines, bands, tSamples, tLines, &data);
				if (rc == 0){
					fprintf(stderr, "readIsis3Core(): Unable to read Core data from \"%s\"\n", dataFileName);
				}
				else if (rc < 0){
					fprintf(stderr, "readIsis3Core(): Partially read Core data from \"%s\"\n", dataFileName);
				}
			}
			else {
				size_t readSize;
				if ((data = (char *)calloc(dataSize, iom_NBYTES(eFmt))) == NULL){
					fprintf(stderr, "readIsis3Core(): ERROR! Unable to allocate %ld bytes.\n", dataSize*iom_NBYTES(eFmt));
					rc = 0;
				}
				else {
					if ((readSize = fread(data, iom_NBYTES(eFmt), dataSize, dfp)) != dataSize){
						fprintf(stderr, "readIsis3Core(): Partially read Core data from \"%s\" (requested: %ld items, read: %ld items)\n",
							dataFileName, dataSize, readSize);
					}
				}
			}
		}

		if (dfp != NULL){
			fclose(dfp);
		}

		// byte-swap and convert to target format -- swap_endian(data,dataSize,iom_NBYTESI(iFmt));
		iFmt =  iom_byte_swap_data(data, dataSize, eFmt);
		
		/* TODO select internal format based on the determined internal format, the base and multiplier */
		if (base != 0.0 && multiplier != 1.0){
			oiFmt = iom_FLOAT;

			if (iom_NBYTESI(iFmt) < iom_NBYTESI(oiFmt)){
				data = realloc(data, dataSize * iom_NBYTESI(oiFmt));
				if (data == NULL){
					fprintf(stderr, "readIsis3Core(): Unable to realloc %ld bytes to %ld bytes\n", dataSize*iom_NBYTESI(iFmt), dataSize*iom_NBYTESI(oiFmt));
				}
				else {
					int inputWordSize = iom_NBYTESI(iFmt);
					int outputWordSize = iom_NBYTESI(oiFmt);
					double dn;
					for(ii=dataSize-1; ii>=0; ii--){
						dn = getDnAsDouble(iFmt, data + ii*inputWordSize);
						dn = dn*multiplier + base;
						*(float *)(data + ii*outputWordSize) = dn;
					}
				}
			}
			else {
				int inputWordSize = iom_NBYTESI(iFmt);
				int outputWordSize = iom_NBYTESI(oiFmt);
				double dn;
				for(ii=0; ii<dataSize; ii++){
					dn = getDnAsDouble(iFmt, data + ii*inputWordSize);
					dn = dn*multiplier + base;
					*(float *)(data + ii*outputWordSize) = dn;
				}
			}
			iFmt = iom_FLOAT;
		}

		if (data != NULL){
			result = newVal(org, samples, lines, bands, ihfmt2vfmt(iFmt), data);
		}
	}

	if (dataFileName != NULL)
		free(dataFileName);
	

	return result;
}

struct Isis3Field {
	char *name;
	iom_edf eFmt;
	iom_idf iFmt;
	int byteOffset;
	int itemSize;
	int itemCount;
	int byteSize;
};

static struct Isis3Field *
findTblFields(Var *coreObj, int *nFields){
	int i, n, m;
	struct Isis3Field *fields;
	Var *e;
	int byteOffset = 0;
	const char *eFmtStr = NULL;
	const char *byteOrderStr = NULL;

	// ByteOrder lives in the top level of table object
	byteOrderStr = getStrKeyValFromStruct(coreObj, "ByteOrder", "Lsb");

	n = get_struct_count(coreObj);
	fields = (struct Isis3Field *)calloc(n, sizeof(struct Isis3Field));

	// TODO sort fields once field order is added
	m = 0;
	for(i=0; i<n; i++){
		get_struct_element(coreObj, i, NULL, &e);
		if (e == NULL || V_TYPE(e) != ID_STRUCT){
			continue;
		}
		if (strcmp(getStrKeyValFromStruct(e,ISIS3_STRUCT_TYPE_KEY, "unknown"),"field") == 0){
			fields[m].name = getStrKeyValFromStruct(e,"Name",NULL);
			eFmtStr = getStrKeyValFromStruct(e,"Type",NULL);
			fields[m].eFmt = iomConvertIsis3Type(eFmtStr,byteOrderStr);
			fields[m].itemCount = getIntKeyValFromStruct(e,"Size",0);
			fields[m].itemSize = iom_NBYTES(fields[m].eFmt);
			fields[m].byteSize = fields[m].itemCount * fields[m].itemSize;
			fields[m].byteOffset = byteOffset;

			byteOffset += fields[m].byteSize;
			m++;
		}
	}

	fields = (struct Isis3Field *)realloc(fields, m*sizeof(struct Isis3Field));
	*nFields = m;

	return fields;
}

static Var *
readIsis3Tbl(Var *coreObj, const char *lblFileName){
	Var *result = NULL;
	long startByte;
	int rows;
	long tblSize;
	int rowSize;
	int nFields = 0;
	char **fieldData = NULL;
	struct Isis3Field *fields = NULL;
	const char *tblName = NULL;
	char *dataFileName = NULL;
	int i,j,k;
	FILE *dfp;
	char *buff = NULL;


	startByte = getIntKeyValFromStruct(coreObj,"StartByte",0);
	tblSize = getIntKeyValFromStruct(coreObj,"Bytes",0);
	rows = getIntKeyValFromStruct(coreObj,"Records",0);
	tblName = getStrKeyValFromStruct(coreObj,"Name", NULL);
	rowSize = tblSize/rows;

	fields = findTblFields(coreObj, &nFields);

	buff = (char *)calloc(rowSize, sizeof(char));

	// TODO add object nmber and group within object number
	fieldData = (char **)calloc(nFields, sizeof(char **));
	for(i=0; i<nFields; i++){
		fieldData[i] = (char *)calloc(rows, fields[i].byteSize);
	}

	dataFileName = buildDataFileName(coreObj, "Table", lblFileName);

	if (VERBOSE > 2)
		fprintf(stderr, "Reading Table [%s] from \"%s\" at start byte %d\n", tblName, dataFileName, startByte);
	if ((dfp = fopen(dataFileName,"rb")) == NULL){
		perror(dataFileName);
	}
	else {
		if (fseek(dfp, startByte-1, SEEK_SET) < 0){
			perror(dataFileName);
		}
		else {

			// read data
			for(j=0; j<rows; j++){
				if (fread(buff, rowSize, 1, dfp) != 1){
					perror(dataFileName);
					break;
				}
				for(i=0; i<nFields; i++){
					for(k=0; k<fields[i].itemCount; k++){
						memcpy(fieldData[i]+j*fields[i].byteSize+k*fields[i].itemSize, buff+fields[i].byteOffset, fields[i].itemSize);
					}
				}
			}
		}
	}

	if (dfp != NULL){
		fclose(dfp);
	}

	// byte swap if needed
	for(i=0; i<nFields; i++){
		fields[i].iFmt = iom_byte_swap_data(fieldData[i], rows*fields[i].byteSize, fields[i].eFmt);
	}

	result = new_struct(nFields);
	for(i=0; i<nFields; i++){
		Var *e = newVal(BSQ, fields[i].itemCount, rows, 1, ihfmt2vfmt(fields[i].iFmt), fieldData[i]);
		add_struct(result, strdup(fields[i].name), e);
	}

	if (dataFileName != NULL)
		free(dataFileName);

	return result;
}

static Var *
readIsis3OrgLbl(Var *coreObj, const char *lblFileName){
	long startByte = 0;
	int byteSize = 0;
	char *data = NULL;
	char *dataFileName = NULL;
	FILE *dfp = NULL;
	char **pcs = NULL;
	int nPcs = 0;
	Var *result = NULL;
	int i;

	startByte = getIntKeyValFromStruct(coreObj,"StartByte",0);
	byteSize = getIntKeyValFromStruct(coreObj,"Bytes",0);

	dataFileName = buildDataFileName(coreObj, "OriginalLabel", lblFileName);

	data = (char *)calloc(byteSize, sizeof(char));

	if (VERBOSE > 2)
		fprintf(stderr, "Reading OriginalLabel from \"%s\" at start byte %d\n", dataFileName, startByte);
	if ((dfp = fopen(dataFileName,"rb")) == NULL){
		perror(dataFileName);
	}
	else {
		if (fseek(dfp, startByte-1, SEEK_SET) < 0){
			perror(dataFileName);
		}
		else {
			if (fread(data, sizeof(char), byteSize, dfp) != byteSize){
				perror(dataFileName);
			}
			split_str(data, "\n", &nPcs, &pcs);
			for(i=0; i<nPcs; i++){
				pcs[i] = strdup(pcs[i]);
			}
		}
	}

	if (data != NULL)
		free(data);

	if (dfp != NULL)
		fclose(dfp);

	if (dataFileName != NULL)
		free(dataFileName);

	result = newText(nPcs,pcs==NULL?(char **)calloc(1,sizeof(char **)):pcs);

	return result;
}

static Var *
readIsis3Hist(Var *coreObj, const char *lblFileName, int useNames, int useUnits){
	char *data = NULL;
	long startByte = 0;
	int byteSize = 0;
	char *dataFileName = NULL;
	FILE *dfp = NULL;
	char *path = "histroot";
	int lineNum = 0;
	Var *result = NULL;

	startByte = getIntKeyValFromStruct(coreObj,"StartByte",0);
	byteSize = getIntKeyValFromStruct(coreObj,"Bytes",0);

	dataFileName = buildDataFileName(coreObj, "History", lblFileName);

	if (VERBOSE > 2)
		fprintf(stderr, "Reading History from \"%s\" at start byte %d\n", dataFileName, startByte);

	if ((dfp = fopen(dataFileName,"rb")) == NULL){
		perror(dataFileName);
	}
	else {
		if (fseek(dfp, startByte-1, SEEK_SET) < 0){
			perror(dataFileName);
		}
		else {
			// traverseIsis3Lbl()
			//while(read_pvl_line(dfp, line)){
			//}
			result = new_struct(0);
			traverseIsis3Lbl(dataFileName, dfp, result, useNames, useUnits, 0, path, &lineNum, (startByte-1+byteSize));
		}
	}

	if (dfp != NULL){
		fclose(dfp);
	}

	if (dataFileName != NULL)
		free(dataFileName);

	return result;
}

static char *
getIsis3StructType(const char *key, const char *val){
	static char isis3StructType[1024];
	char *key_lower;
	char *val_lower;
	
	strcpy(key_lower=(char *)alloca(strlen(key)+1), key);
	lowercase(key_lower);

	strcpy(val_lower=(char *)alloca(strlen(val)+1), val);
	lowercase(val_lower);

	if (strcmp(val,"Table")==0 || strcmp(val,"History")==0 || strcmp(val,"Field")==0){
		strcpy(isis3StructType,val_lower);
	}
	else {
		strcpy(isis3StructType,key_lower);
	}

	return isis3StructType;
}

static void
findIsis3ObjsByType0(Var *objRoot, const char *objRootName, Var *objParent, const char *objType, Var ***found, char ***foundNames, Var ***foundParents, int *nFound){
	int count, j;
	Var *e;
	char *name;

	if (V_TYPE(objRoot) == ID_STRUCT){
    	count = get_struct_count(objRoot);
    	for (j = 0; j < count; j++) {
			get_struct_element(objRoot, j, &name, &e);
			if (name != NULL && strcmp(name, ISIS3_OBJ_TYPE_KEY) == 0){
				if (strcmp(V_STRING(e),objType) == 0){
					*found = (Var **)realloc(*found, (*nFound) * sizeof(Var *));
					*foundNames = (char **)realloc(*foundNames, (*nFound) * sizeof(char *));
					*foundParents = (Var **)realloc(*foundParents, (*nFound) * sizeof(Var *));
					(*found)[*nFound] = objRoot;
					(*foundNames)[*nFound] = objRootName;
					(*foundParents)[*nFound] = objParent;
					(*nFound)++;
					if (VERBOSE > 4){
						fprintf(stderr,"findIsis3ObjsByType0(): Found %d \"%s\" object (%p) named \"%s\" with parent %p\n",
							*nFound, objType, objRoot, objRootName, objParent);
					}
				}
			}
			else if (V_TYPE(e) == ID_STRUCT){
				findIsis3ObjsByType0(e,name,objRoot,objType,found,foundNames,foundParents,nFound);
			}
		}
	}
}

static void
findIsis3ObjsByType(Var *objRoot, const char *objType, Var ***found, char ***foundNames, Var ***foundParents, int *nFound){
	*found = NULL;
	*foundNames = NULL;
	*foundParents = NULL;
	*nFound = 0;
	findIsis3ObjsByType0(objRoot,NULL,NULL,objType,found,foundNames,foundParents,nFound);
}

static int
findFirstIsis3ObjByType(Var *objRoot, const char *objType, Var **found, char **foundName, Var **foundParent){
	Var **_found = NULL;
	Var **_foundParent = NULL;
	char **_foundName = NULL;
	int nFound = 0;

	findIsis3ObjsByType(objRoot, objType, &_found, &_foundName, &_foundParent, &nFound);

	if (nFound > 0){
		*found = _found[0];
		*foundName = _foundName[0];
		*foundParent = _foundParent[0];

		free(_found);
		free(_foundName);
		free(_foundParent);
	}

	return nFound;
}



static Var *
traverseIsis3Lbl(const char *lbl_file_name, FILE *fp, Var *root, int use_names, int use_units, int read_data, const char *path, int *line_num, long file_limit){
	char line[2046];
	Var *e = NULL;
	Var *e_name = NULL;
	char *name = NULL;
	char *line_copy = NULL;
	int npcs = 0, i;
	char **pcs = NULL;
	char *sub_path = NULL;
	Var *data_var = NULL;

	while(read_pvl_line(fp, line, file_limit)){
		(*line_num)++;

		//if (strlen(line) == 0){
		//	break;
		//}
		trim(line, NULL);

		//split_string(line_copy = strdup(line), &npcs, &pcs, "=");
		split_str(line_copy = strdup(line), "=", &npcs, &pcs);
		for(i=0; i<npcs; i++){
			trim(pcs[i], NULL);
		}
		
		if (npcs > 1){ // all label lines except its end has a key = value form
			if (strcmp(pcs[0],"Object") == 0 || strcmp(pcs[0],"Group") == 0){
				sprintf(sub_path = malloc(strlen(path)+strlen(".")+strlen(pcs[1])+1), "%s.%s", path, pcs[1]);
				e = new_struct(0);
				traverseIsis3Lbl(lbl_file_name, fp, e, use_names, use_units, read_data, sub_path, line_num, file_limit);
				add_struct(e,strdup(ISIS3_OBJ_TYPE_KEY), newString(strdup(pcs[1])));
				add_struct(e,strdup(ISIS3_STRUCT_TYPE_KEY), newString(strdup(getIsis3StructType(pcs[0],pcs[1]))));
				find_struct(e,"Name",&e_name);
				name = buildName(root, use_names && e_name != NULL? V_STRING(e_name): pcs[1]);
				add_struct(root,name,e);
				if (VERBOSE > 3)
					fprintf(stderr, "%s %s [%s] (%p) added to %s (%p)\n", pcs[0], pcs[1], name, e, path, root);
				if (read_data && strcmp(pcs[0],"Object") == 0){
					data_var = NULL;
					if (strcmp(pcs[1],"Core") == 0){
						data_var = readIsis3Core(e, lbl_file_name);
					}
					else if (strcmp(pcs[1],"Table") == 0){
						data_var = readIsis3Tbl(e, lbl_file_name);
					}
					else if (strcmp(pcs[1],"Label") == 0){
						// already read by traverseIsis3Lbl
					}
					else if (strcmp(pcs[1],"OriginalLabel") == 0){
						data_var = readIsis3OrgLbl(e, lbl_file_name);
					}
					else if (strcmp(pcs[1],"History") == 0){
						data_var = readIsis3Hist(e, lbl_file_name, use_names, use_units);
					}
					if (data_var != NULL){
						add_struct(e, strdup("data"), data_var);
					}
				}
				free(sub_path);
			}
			else {
				parseAndAddKeyVal(root,pcs[0],pcs[1],use_units);
				//fprintf(stderr, "Element %s = %s added to %s\n", pcs[0], pcs[1], path);
			}
		}

		free(line_copy);
		free(pcs);

		// end of object / label
		if (strcmp(line, "End") == 0 || strcmp(line, "End_Object") == 0 || strcmp(line, "End_Group") == 0){
			break;
		}
	}

	return(root);
}

static void
removeIsis3ObjsFromStruct(Var *root, const char *objType){
	Var **found_objs = NULL;
	char **found_names = NULL;
	Var **found_obj_parents = NULL;
	int n_found = 0;
	int i = 0;
	Var *e = NULL;

	findIsis3ObjsByType(root,objType,&found_objs,&found_names,&found_obj_parents,&n_found);
	if (VERBOSE > 3){
		fprintf(stderr, "Found %d %s objects.\n", n_found, objType);
	}

	for(i=0; i<n_found; i++){
		if (found_obj_parents[i] != NULL && found_names[i] != NULL){
			if (VERBOSE > 3){
				fprintf(stderr, "Removing %s object named %s\n", objType, found_names[i]);
			}
			e = remove_struct_by_key(found_obj_parents[i], found_names[i]);
			if (e != NULL){
				mem_claim(e);
				free_var(e);
			}
		}
	}

	if (n_found > 0){
		free(found_objs);
		free(found_names);
		free(found_obj_parents);
	}
}

static int
moveIsis3CoreDataToTopLevel(Var *root){
	Var **found_objs = NULL;
	char **found_names = NULL;
	Var **found_obj_parents = NULL;
	int n_found = 0;
	int i = 0;
	Var *e = NULL;
	char *objType = "Core";
	char *eName = "data";
	int rc = 0;

	findIsis3ObjsByType(root,objType,&found_objs,&found_names,&found_obj_parents,&n_found);
	if (VERBOSE > 3){
		fprintf(stderr, "Found %d %s objects.\n", n_found, objType);
	}

	if (n_found > 0){
		if (find_struct(found_objs[0], eName, NULL) >= 0){
			e = remove_struct_by_key(found_objs[0], eName);
			if (e != NULL){
				mem_claim(e);
				add_struct(root, strdup("core"), e);

				rc = 1;
			}
			else {
				if (VERBOSE > 2){
					fprintf(stderr, "moveIsis3CoreDataToTopLevel(): \"%s\" element could not be removed from \"%s\" (%p)\n",
						eName, objType, e);
				}
			}
		}
		else {
			if (VERBOSE > 2){
				fprintf(stderr, "moveIsis3CoreDataToTopLevel(): object type \"%s\" not found\n", objType);
			}
		}

		free(found_objs);
		free(found_names);
		free(found_obj_parents);
	}

	return 0;
}

static int
reorgIsis3HistoryObj(Var *root){
	const char *historyObjType = "History";
	const char *dataObjName = "data";
	Var *e = NULL;
	Var *historyObj = NULL, *historyObjParent = NULL;
	char *historyObjName = NULL;
	Var *dataObj = NULL;
	char *eName = NULL;
	char *saveName = NULL;
	int rc = 1;
	int j, n = 0;

	if (findFirstIsis3ObjByType(root,historyObjType,&historyObj,&historyObjName,&historyObjParent)){

		find_struct(historyObj, dataObjName, &dataObj);
		if (dataObj != NULL){
			n = get_struct_count(dataObj);
			for(j=0; j<n; j++){
				get_struct_element(dataObj, j, &eName, &e);
				saveName = strdup(eName);
				e = remove_struct_by_key(dataObj, eName);
				if (e != NULL){
					mem_claim(e);
					add_struct(historyObj, saveName, e);
				}
				else {
					if (VERBOSE > 2){
						fprintf(stderr, "reorgIsis3HistoryObj(): \"%s\" element could not be removed from \"%s\" object (%p)\n",
							saveName, historyObjName, historyObj);
					}
					rc=0;
				}
			}

			e = remove_struct_by_key(historyObj, dataObjName);
			if (e != NULL){
				mem_claim(e);
				free_var(e);
			}
			else {
				if (VERBOSE > 2){
					fprintf(stderr, "reorgIsis3HistoryObj(): \"%s\" element could not be removed from \"%s\" object (%p)\n",
						dataObjName, strdup(historyObjName), historyObj);
				}
				rc=0;
			}
		}
		else {
			if (VERBOSE > 2){
				fprintf(stderr, "reorgisis3HistoryObj(): object \"%s\" not found in \"%s\" object (%p)\n",	
					dataObjName, historyObjName, historyObj);
			}
			rc=0;
		}
	}
	else {
		if (VERBOSE > 2){
			fprintf(stderr, "reorgIsis3HistoryObj(): \"%s\" object not found\n", historyObjType);
		}
		rc = 0;
	}

	return rc;
}

static int
moveIsis3HistoryToCore(Var *root){
	const char *historyObjType = "History";
	const char *coreObjType = "Core";
	Var *e = NULL;
	Var *historyObj = NULL, *historyObjParent = NULL;
	char *historyObjName = NULL;
	Var *coreObj = NULL, *coreObjParent = NULL;
	char *coreObjName = NULL;
	char *saveHistoryObjName = NULL;
	int rc = 0;

	if (findFirstIsis3ObjByType(root,coreObjType,&coreObj,&coreObjName,&coreObjParent)){
	    if (findFirstIsis3ObjByType(root,historyObjType,&historyObj,&historyObjName,&historyObjParent)){

			saveHistoryObjName = strdup(historyObjName);
			e = remove_struct_by_key(historyObjParent, historyObjName);
			if (e != NULL){
				mem_claim(e);
				add_struct(coreObjParent, saveHistoryObjName, e);
				rc = 1;
			}
			else {
				if (VERBOSE > 2){
					fprintf(stderr, "moveIsis3IsisHistoryToCore(): \"%s\" element could not be removed from \"%s\" object (%p)\n",
						saveHistoryObjName, historyObjType, e);
				}
				rc = 0;
			}
		}
		else {
			if (VERBOSE > 2){
				fprintf(stderr, "moveIsis3IsisHistoryToCore(): \"%s\" object not found\n", historyObjType);
			}
			rc = 0;
		}
	}
	else {
		if (VERBOSE > 2){
			fprintf(stderr, "moveIsis3IsisHistoryToCore(): \"%s\" object not found\n", coreObjType);
		}
		rc = 0;
	}

	return rc;
}

static int
undoReorgIsis3HistoryObj(Var *root){
	const char *historyObjType = "History";
	const char *dataObjName = "data";
	Var *e = NULL;
	Var *historyObj = NULL, *historyObjParent = NULL;
	char *historyObjName = NULL;
	Var *dataObj = NULL;
	char *eName = NULL;
	char *saveName = NULL;
	int rc = 1;
	int j, n = 0;

	if (findFirstIsis3ObjByType(root,historyObjType,&historyObj,&historyObjName,&historyObjParent)){

		find_struct(historyObj, dataObjName, &dataObj);
		if (dataObj == NULL){
			// create a sub-struct called "data"
			add_struct(historyObj, strdup(dataObjName), dataObj = new_struct(0));

			// move structs into "data" sub-struct
			n = get_struct_count(historyObj);
			for(j=0; j<n; j++){
				get_struct_element(historyObj, j, &eName, &e);
				if (V_TYPE(e) == ID_STRUCT){
					if (VERBOSE > 3){
						fprintf(stderr, "undoReorgIsis3HistroyObj(): Moving \"%s\" struct (%p) from \"%s\" object (%p) to \"%s\" object (%p)\n",
							eName, e, historyObjType, historyObj, dataObjName, dataObj);
					}
					saveName = strdup(eName);
					e = remove_struct_by_key(historyObj, eName);
					if (e != NULL){
						mem_claim(e);
						add_struct(dataObj, saveName, e);
					}
					else {
						if (VERBOSE > 3){
							fprintf(stderr, "undoReorgIsis3HistoryObj(): \"%s\" element could not be removed from \"%s\" object (%p)\n",
								saveName, historyObjName, historyObj);
						}
						rc=0;
					}
				}
			}
		}
		else {
			if (VERBOSE > 2){
				fprintf(stderr, "undoReorgisis3HistoryObj(): object \"%s\" exists already in \"%s\" object (%p). Not reorganizing.\n",	
					dataObjName, historyObjName, historyObj);
			}
			rc=0;
		}
	}
	else {
		if (VERBOSE > 3){
			fprintf(stderr, "undoReorgIsis3HistoryObj(): \"%s\" object not found\n", historyObjType);
		}
		rc = 0;
	}

	return rc;
}


static Var *
do_loadISIS3(vfuncptr func, char *filename, int read_data, int use_names,
		int use_units, int include_tables, int include_original_label,
		int mimic_io_module) {

	char *fname = NULL;
	FILE *fp = NULL;
	int line_num = 0;
	Var **found_objs = NULL;
	char **found_names = NULL;
	Var **found_obj_parents = NULL;
	int n_found = 0;
	int i = 0;
	Var *e = NULL;

	Var *v = new_struct(0);

	if ((fname = dv_locate_file(filename)) == (char*) NULL) {
		parse_error("%s: Unable to expand filename %s\n", func->name, filename);
		return (NULL);
	}

	if (access(fname, R_OK) != 0) {
		parse_error("%s: Unable to find file %s (expanded to %s).", func->name, filename, fname);
		return (NULL);
	}

	/* is the file compressed */
	if ((fp = fopen(fname, "rb")) != NULL) {
		if (iom_is_compressed(fp)) {
			fclose(fp);
			fname = iom_uncompress_with_name(fname);
			fp = fopen(fname, "rb");
		}
	}

	// read label
	traverseIsis3Lbl(fname, fp, v, use_names, use_units, read_data, "root", &line_num, -1);

	// remove unwanted objects
	if (!include_tables){
		removeIsis3ObjsFromStruct(v,"Table");
	}

	if (!include_original_label){
		removeIsis3ObjsFromStruct(v,"OriginalLabel");
	}

	// TODO read data separately from label

	if (mimic_io_module){
		// move IsisCub.Core.data to IsisCub.core
		moveIsis3CoreDataToTopLevel(v);

		// move Core.History.data.* to Core.History and delete Core.History.data
		reorgIsis3HistoryObj(v);

		// move IsisCub.History to IsisCub.Core.History
		moveIsis3HistoryToCore(v);

		// move IsisCub.OriginalLabel to IsisCub.Core.OriginalLabel
	}

	/*
	found_objs = NULL; found_names = NULL; found_obj_parents = NULL; n_found = 0;
	findIsis3ObjsByType(v,"Core",&found_objs,&found_names,&found_obj_parents,&n_found);
	fprintf(stderr, "Found %d Core objects.\n", n_found);
	found_objs = NULL; found_names = NULL; found_obj_parents = NULL; n_found = 0;
	findIsis3ObjsByType(v,"Table",&found_objs,&found_names,&found_obj_parents,&n_found);
	fprintf(stderr, "Found %d Table objects.\n", n_found);
	found_objs = NULL; found_names = NULL; found_obj_parents = NULL; n_found = 0;
	findIsis3ObjsByType(v,"History",&found_objs,&found_names,&found_obj_parents,&n_found);
	fprintf(stderr, "Found %d History objects.\n", n_found);
	found_objs = NULL; found_names = NULL; found_obj_parents = NULL; n_found = 0;
	findIsis3ObjsByType(v,"OriginalLabel",&found_objs,&found_names,&found_obj_parents,&n_found);
	fprintf(stderr, "Found %d OriginalLabel objects.\n", n_found);
	*/


	fclose(fp);

	if (filename != fname){
		free(fname);
	}

	return (v);
}

char get_keyword_datatype(char * value, char * name) {
	/* Determines the davinci datatype to apply to a value string, given its value
	 and its name for hints. */
	char * endptr;
	int intval;
	double floatval;
	int is_int = 0, is_double = 0;
	errno = 0;

	/* check for int value. Note that the whole string must convert to be an int
	 or it is more likely a string like a date/time value */

	intval = strtol(value, &endptr, 10);
	if (errno)
		is_int = 0;
	else
		is_int = 1;
	if (endptr != value + strlen(value))
		is_int = 0;

	/* check for float value. Note that like the int, the whole string must convert
	 to be a float or it is more likely a string like a date/time value */

	floatval = strtod(value, &endptr);
	if (errno)
		is_double = 0;
	else
		is_double = 1;
	if (endptr != value + strlen(value))
		is_double = 0;

	/* if both tests pass, check to see if they are numerically equal. Floating point
	 values only occasionally integral, and davinci can do the appropriate casting
	 in any case, so it's a good compromise. */

	/*  If the name of the field contains the string 'Version', don't translate it
	 to a number, but keep it as a string.
	 */

	if (name != NULL && strstr(name, "Version") != NULL) {
		is_int = 0;
		is_double = 0;
	}
	/* drd
	 * If the name contains the string 'SpacecraftClockCount', keep this as a string
	 */

	if (name != NULL && strstr(name, "SpacecraftClockCount") != NULL) {
		is_int = 0;
		is_double = 0;
	}

	/* drd
	 * If the value is an empty string of "", keep it a string
	 */

	if ((name != NULL) && (value[0] == '\"') && (value[1] == '\"')) {
		is_int = 0;
		is_double = 0;
		value[0] = '\0'; // The output routine will give us the desired "" for "Nothing"
	}

	if (name != NULL) {
		if (is_int && is_double) {
			if (intval == floatval) {
				is_double = 0;
				// drd added one more test -- if there is a decimal point, leave it a double
				if (strstr(value, ".") != NULL)
					is_double = 1;
			} else {
				is_int = 0;
			}
		}
	}

	if (is_double)
		return 'd';
	if (is_int)
		return 'i';
	return 'c';

}

void add_converted_to_struct(Var * dv_struct, char * name, char * value) {
	/* Attempts to convert keyword values to integers and floats to determine if
	 the value supplied is a numeric value. The rules are:
	 Try to make it an int and a float.
	 Compare the values and if they are equal, make it an int
	 UNLESS they are equal and the string has a "." in it // drd added this line
	 If they are not, make it a float.
	 If only one conversion worked, use that conversion.
	 If neither conversion worked, then make it a string.
	 */

	char datatype;

	datatype = get_keyword_datatype(value, name);

	if (datatype == 'i') {
		add_struct(dv_struct, name, newInt(atol(value)));
	} else if (datatype == 'd') {
		add_struct(dv_struct, name, newDouble(atof(value)));
	} else {
		add_struct(dv_struct, name, newString(strdup(value)));
	}
}


/***********************************************************/
/*
 * What we have are item-=-value-units constructs like:
 * string1    string2    string3    string4
 *    item          =      value    units
 * The thing is, string3 may have spaces in it.
 * Units is optional.  If string3 has spaces in it,
 * then string4 is just the next text word of what should be part of string3, and string3 is truncated.
 * So we have this function which returns an offset to the first letter in the first word past the string2 '=' sign
 */
int stringFinder(FILE* fp) {
	int i = 0;
	int sub_i = 0;
	int innerString;
	int length;
	char inBuffer[100];
	char moreBuffer[4096];

// So what about the case where there is no '=' in here?
// This was fixed before sscanf() is called

	while (inputString[i] != '=') {
		i++;
	}
	i++; // Now we are past the '='
// There might be 'spaces'
	while (inputString[i] == 0x20) { // 0x20 is a space, remove leading spaces
		i++;
	}

	/* drd
	 * What we have found is strings of the form "", just an empty string
	 * This we will just return
	 */

	if ((inputString[i] == '\"') && (inputString[i + 1] == '\"')) {
		return i;
	}

// There might be strings with embedded spaces
// These strings might be enclosed in double quotes
// I don't want the double quotes
// If these do remain, then strings with embedded spaces will print like
//                  ""This is a string with embedded spaces""
// What I want is
//                   "This is a string with embedded spaces"
// drd added:
// Also, I have found cases where the string is continued on the next line(s)
// This means I need to read more to get the rest of the string
	if (inputString[i] == 0x22) { // 0x22 is a "
		inputString[i] = 0x20; // now the 0x22 is a space
		i++; // now past where the " was

		// there must be another 0x22, or we need to read more

		if (strstr(inputString, "\"") == NULL) {
			strcpy(moreBuffer, &inputString[i]);
			strcat(moreBuffer, "\n"); // This was removed before we got here
			i = 0; // Now we go to the beginning

			do {  // you just don't see do-while loops very often
				sub_i = 0;
				fgets(inBuffer, 99, fp);

				while (inBuffer[sub_i] == 0x20) { // 0x20 is a space, remove leading space
					sub_i++;
				}

				strcat(moreBuffer, &inBuffer[sub_i]);
			} while (strstr(&inBuffer[sub_i], "\"") == NULL);

			strcpy(inputString, moreBuffer);
		}

		length = strlen(inputString);
		for (innerString = i; innerString < length; innerString++) {
			if (inputString[innerString] == 0x22) {
				inputString[innerString] = '\0';
			}
		}
	}

	return i;
}

/*
 * I have seen names in ISIS3 files that include minus signs and dots.
 * I have not seen all these other symbols, but they could cause a problem
 * Replace as shown, and the string becomes a C name that davinci can parse
 */
int cNameMaker(char *inputString) {
	int result = 0;
	int i;

	for (i = 0; i < strlen(inputString); i++) {
		switch (inputString[i]) {
		case '-':   // a minus sign
		case '.':   // a dot
		case ':':   // a colon
		case '+':   // a plus sign
		case ';':   // a semicolon
		case ' ':   // a space, not very possible
			inputString[i] = '_'; // each individually replace by an underbar
			break;
		default:
			; // nothing, just leave it alone
		}

	}

	return result; // I don't see a failure possible here, so for now, always good
}


int getCubeParams(FILE *fp) {
	int retVal = 1;
	int count;
	fgets(inputString, 2046, fp);
	sscanf(inputString, "%s%s%s%s", string1, string2, string3, string4);
	if (strcmp("IsisCube", string3) != 0) {
		parse_error("This is not an Isis3 Cube\n");
		return -1;
	}

	while (strcmp("End_Object", string1) != 0) {
		fgets(inputString, 2046, fp);
		count = sscanf(inputString, "%s%s%s%s", string1, string2, string3,
				string4);
		if (strlen(inputString) < 3) {  // Some blank lines
			continue;
		}

		if (count != 3) { // There something to parse out only if there are three strings
			continue;
		}

		if (strcmp("StartByte", string1) == 0) {
			sscanf(string3, "%d", &StartByte);
		}

		else if (strcmp("Format", string1) == 0) {
			if (strcmp("Tile", string3) == 0) {
				Format = I3Tile;
			} else {
				Format = BandSequential;
			}
		}

		else if (strcmp("TileSamples", string1) == 0) {
			sscanf(string3, "%d", &TileSamples);
		}

		else if (strcmp("TileLines", string1) == 0) {
			sscanf(string3, "%d", &TileLines);
		}

		else if (strcmp("Samples", string1) == 0) {
			sscanf(string3, "%d", &Samples);
		}

		else if (strcmp("Lines", string1) == 0) {
			sscanf(string3, "%d", &Lines);
		}

		else if (strcmp("Bands", string1) == 0) {
			sscanf(string3, "%d", &totalBands);
		}

		else if (strcmp("Type", string1) == 0) {
			if (strcmp("UnsignedByte", string3) == 0) {
				sampleSize = 1;
			} else if (strcmp("SignedWord", string3) == 0) {
				sampleSize = 2;
			} else {
				sampleSize = 4; // only other choice is Real which is really float of size 4
			}
		}

		else if (strcmp("ByteOrder", string1) == 0) {
			if (strcmp("Lsb", string3) == 0) {
				ByteOrder = Lsb;
			} else {
				ByteOrder = Msb;
			}
		}

		else if (strcmp("Base", string1) == 0) {
			sscanf(string3, "%lf", &Base);
		}

		else if (strcmp("Multiplier", string1) == 0) {
			sscanf(string3, "%lf", &Multiplier);
		}

		else {
			; // nothing for now
		}
	} // end of the while loop

	// parse_error("Completed parsing cube parameters...\n");

	return retVal;
}

int writeCube(FILE *fp, minIsisInfo *isisinfo, unsigned char *data) {
    unsigned char *cubeData = NULL;
    unsigned char outBuffer[4];
    unsigned char swapBuffer[4];
    unsigned char fakeBuffer[] = {0,0,0,0};
    int cubeElement = 0;
    int x, y, z;
    int writeCount = 0;
    int wrtSampleSize = 0;
    size_t wrtTileSize = 0;
    size_t wrtTileSamples = 0;

    size_t wrtSubTileSize = 0;
    size_t wrtTiles = 0;
    size_t wrt_row = 0;
    size_t wrtRow = 0;
    size_t wrtBands = 0;
    size_t wrtTilesPerRow = 0;
    size_t wrtSubTileSamples = 0;
    size_t wrtTotalRows = 0;
    size_t wrtSubTileLines = 0;

    size_t wrtElement = 0;
    size_t wrtOffset = 0;
    size_t wrtAllSized = 0;
#undef OUTDEBUG
#ifdef OUTDEBUG
    FILE *snog;
    snog = fopen("data.txt","wt");
#endif
	if (strcmp("UnsignedByte", isisinfo->Type) == 0) {
		wrtSampleSize = 1;
	} else if (strcmp("SignedWord", isisinfo->Type) == 0) {
		wrtSampleSize = 2;
	} else {
		wrtSampleSize = 4; // only other choice is Real which is really float of size 4
	}

    wrtAllSized = (size_t) isisinfo->Samples * (size_t) isisinfo->Lines * (size_t) isisinfo->Bands * (size_t) wrtSampleSize;

    if (wrtAllSized >= 2147483647ll) {
        char biggie[64];
        sprintf(biggie,"%lld", wrtAllSized);
        commaize(biggie);
        parse_error(
                "Warning:  Size is %s bytes.\n", biggie);
    }

    cubeData = data;

    if ( strcmp (isisinfo->Format, "BandSequential") == 0) {

        wrtOffset = 0;  // This is the offset in to the storage structure
        for (z = 0; z < isisinfo->Bands; z++) {
            for (y = 0; y < isisinfo->Lines; y++) {
                for (x = 0; x < isisinfo->Samples; x++) {
                    for (wrtElement = 0; wrtElement < wrtSampleSize; wrtElement++) {
                         outBuffer[wrtElement] = cubeData[wrtOffset + wrtElement];
                    }
                    if ( strcmp(isisinfo->ByteOrder, "Lsb")== 0) {
                        writeCount = fwrite(outBuffer, wrtSampleSize, 1, fp);
                    }
                    else {
                        switch (wrtSampleSize) {
                            case 2:
                                swapBuffer[1] = outBuffer[0];
                                swapBuffer[0] = outBuffer[1];
                                break;
                            case 4:
                                swapBuffer[3] = outBuffer[0];
                                swapBuffer[2] = outBuffer[1];
                                swapBuffer[1] = outBuffer[2];
                                swapBuffer[0] = outBuffer[3];
                                break;
                            default:
                                ;
                        }
                        writeCount = fwrite(swapBuffer, wrtSampleSize, 1, fp);
                    }
                    if (writeCount != 1) {
                        parse_error("Bad Write for Band Sequential Cube");
                        return 0;
                    }

                    wrtOffset += wrtSampleSize;

                } // end x
            } // end y
        } // end z
    } // end BandSequential

    else { // Tiled

        wrtTileSize = isisinfo->TileSamples * isisinfo->TileLines * wrtSampleSize;
        wrtTilesPerRow = isisinfo->Samples / isisinfo->TileSamples;
        wrtSubTileSamples = isisinfo->Samples % isisinfo->TileSamples; // What is left over going across
        wrtSubTileSize = wrtSubTileSamples * isisinfo->TileLines * wrtSampleSize;
        wrtTotalRows = isisinfo->Lines / isisinfo->TileLines;
        wrtSubTileLines = isisinfo->Lines % isisinfo->TileLines; // What is left going down

        if (wrtSubTileSamples != 0) {
            wrtTilesPerRow += 1;
        }
        if (wrtSubTileLines != 0) {
            wrtTotalRows += 1;
        }

        for (wrtBands = 0; wrtBands < isisinfo->Bands; wrtBands++) {
            for (wrtRow = 0; wrtRow < wrtTotalRows; wrtRow++) {
           		for (wrtTiles = 0; wrtTiles < wrtTilesPerRow; wrtTiles++) {
                   	for (wrt_row = 0; wrt_row < isisinfo->TileLines; wrt_row++) {
                        wrtOffset = 0;
                        wrtOffset += wrtBands * (isisinfo->Samples * isisinfo->Lines * wrtSampleSize); // How many whole "sheets" we have read
                        wrtOffset += (wrtRow * wrtTilesPerRow * wrtTileSize); // This is the number of full Rows of full tiles
                        wrtOffset += (wrtTiles * isisinfo->TileSamples * wrtSampleSize); // This is the X offset from the left, tile widths
                        wrtOffset += (wrt_row * isisinfo->TileSamples * (wrtTilesPerRow) * wrtSampleSize); // This is the Y offset

#ifdef OUTDEBUG
 fprintf(snog,"Bands=%d, Rows=%d, row=%3d, Tiles=%d, wrtOffset=%8d\n", wrtBands, wrtRow, wrt_row, wrtTiles,wrtOffset);
#endif
                        writeCount = 1;

                        for (x = 0; x < isisinfo->TileSamples; x++) { // Reading across a tile

                            if (writeCount != 1) {
                                parse_error("Bad Write for Tiled Data");
                                return 0;
                            }

                            if ( (wrtTiles == (wrtTilesPerRow - 1)) &&
                                 (wrtSubTileSamples != 0) ) {

                            	if (x >= wrtSubTileSamples) {
                                    writeCount = fwrite(fakeBuffer, wrtSampleSize, 1, fp);
                                    continue;
                                }
                            }

                            if ( (wrtRow == (wrtTotalRows - 1)) &&
                            	 (wrtSubTileLines != 0) ) {

                                if (wrtRow >= wrtSubTileLines) {
                                    writeCount = fwrite(fakeBuffer, wrtSampleSize, 1, fp);
                                    continue;
                                }
                            }

                            for (wrtElement = 0; wrtElement < wrtSampleSize; wrtElement++) {
                                outBuffer[wrtElement] = cubeData[wrtOffset + wrtElement];
                            }
                            if ( strcmp(isisinfo->ByteOrder, "Lsb") == 0) {
                                writeCount = fwrite(outBuffer, wrtSampleSize, 1, fp);
                            }
                            else {
                                switch (wrtSampleSize) {
                                    case 2:
                                        swapBuffer[1] = outBuffer[0];
                                        swapBuffer[0] = outBuffer[1];
                                        break;
                                    case 4:
                                        swapBuffer[3] = outBuffer[0];
                                        swapBuffer[2] = outBuffer[1];
                                        swapBuffer[1] = outBuffer[2];
                                        swapBuffer[0] = outBuffer[3];
                                        break;
                                    default:
                                        ;
                                }
                                writeCount = fwrite(swapBuffer, wrtSampleSize, 1, fp);
                            }

                            wrtOffset += wrtSampleSize;

                        } // end TileSamples
                    } // end tilesPerRow
                } // end rows
            } // end Rows
        }  // end Bands
    } // end tiled
#ifdef OUTDEBUG
    fclose(snog);
#endif
    cubeData = NULL;
    return 1;
}
